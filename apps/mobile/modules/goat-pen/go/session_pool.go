package penbridge

import (
	"bufio"
	"errors"
	"io"
	"sync"
	"sync/atomic"
	"time"

	"github.com/goat-si/goat/apps/pen/mobile"
)

// The HTTP tunnel's session pool (mobile PRD Phase 0). Every image, video, voice or file request used to dial a fresh
// Pen session (a relay WebSocket plus a Noise handshake: several round trips) and close it after one response. The pool
// keeps a finished session open as an HTTP/1.1 keep-alive connection to the host's phone router and hands it to the
// next request for the same node, so a burst of requests costs one dial.
//
// Bounds come from the contract's phone slots ("Phone slots": 4 per phone key, 8 per path, 12 per node): every open
// session holds one, and the phone's WebSocket needs its own, so a node never has more than tunnelPoolMaxLive sessions
// (busy, idle or dialing) and keeps at most tunnelPoolMaxIdle of them idle, for tunnelPoolIdleTimeout.
const (
	tunnelPoolMaxLive     = 2
	tunnelPoolMaxIdle     = 1
	tunnelPoolIdleTimeout = 30 * time.Second
	// tunnelPoolBusyGrace is how long a request waits for a busy session before a second one is dialed: short
	// requests queue behind each other on one warm session, a long transfer does not hold the others up.
	tunnelPoolBusyGrace = 250 * time.Millisecond
	// tunnelPoolSleepGap is the difference between wall-clock and monotonic idle time that marks a device sleep (the
	// monotonic clock may stop while the wall clock runs): sockets rarely survive one, so the session is dropped.
	tunnelPoolSleepGap = 2 * time.Second
)

var errPoolCancelled = errors.New("cancelled")

// penStream is a Pen service stream as the pool sees it: a byte stream that can say whether it is still fit to carry
// another request (open in both directions, nothing unread).
type penStream interface {
	io.ReadWriteCloser
	idleOK() bool
}

type tunnelDialFunc func(id *mobile.Identity, node *mobile.Node, service string, timeoutMs int) (penStream, error)

func defaultTunnelDial(id *mobile.Identity, node *mobile.Node, service string, timeoutMs int) (penStream, error) {
	stream, err := mobile.Dial(id, node, service, timeoutMs)
	if err != nil {
		return nil, classifyOpen(err)
	}
	return &streamIO{stream: stream}, nil
}

// tunnelPool is the process-wide pool the HTTP tunnel uses.
var tunnelPool = newSessionPool(defaultTunnelDial)

// EvictTunnelSessions drops every idle pooled HTTP tunnel session and keeps the busy ones from going back to the pool,
// so the next request dials fresh, and retires the relay's multiplexed tunnels (they take no new session and close
// with their last one). Call it when the app returns from a long background stay or the network path changed: the OS
// may have killed the sockets without the sessions noticing yet. It returns how many idle sessions it closed.
func EvictTunnelSessions() int {
	mobile.RetireTunnels()
	return tunnelPool.evict()
}

// tunnelConn is one HTTP/1.1 connection over a Pen stream. Its buffered reader lives as long as the stream, because a
// keep-alive response may leave bytes of the next one in the buffer.
type tunnelConn struct {
	rw   io.ReadWriteCloser
	br   *bufio.Reader
	read atomic.Int64

	// Set per exchange by its owner (one request at a time).
	mark        int64
	reusable    bool
	writeFailed bool
	timedOut    bool

	// Guarded by sessionPool.mu.
	np        *nodePool
	epoch     uint64
	idleAt    time.Time
	idleGen   uint64
	idleTimer *time.Timer

	closeOnce sync.Once
	closeErr  error
}

type countingReader struct{ c *tunnelConn }

func (r countingReader) Read(p []byte) (int, error) {
	n, err := r.c.rw.Read(p)
	r.c.read.Add(int64(n))
	return n, err
}

func newTunnelConn(rw io.ReadWriteCloser) *tunnelConn {
	c := &tunnelConn{rw: rw}
	c.br = bufio.NewReader(countingReader{c})
	return c
}

func (c *tunnelConn) Write(p []byte) (int, error) { return c.rw.Write(p) }

func (c *tunnelConn) Close() error {
	c.closeOnce.Do(func() { c.closeErr = c.rw.Close() })
	return c.closeErr
}

// begin starts one request/response exchange.
func (c *tunnelConn) begin() {
	c.mark = c.read.Load()
	c.reusable, c.writeFailed, c.timedOut = false, false, false
}

// gotResponseBytes reports whether the current exchange received any byte from the host.
func (c *tunnelConn) gotResponseBytes() bool { return c.read.Load() > c.mark }

// healthy reports whether an idle connection can carry another request: nothing buffered or unread, and a stream that
// has neither ended nor broken.
func (c *tunnelConn) healthy() bool {
	if c.br.Buffered() > 0 {
		return false
	}
	s, ok := c.rw.(penStream)
	return ok && s.idleOK()
}

type poolResult struct {
	c      *tunnelConn
	reused bool
	err    error
}

type poolWaiter struct {
	ch chan poolResult
	// urgent: this waiter may make a second session dial (it waited out the busy grace, or retries a dead session).
	urgent bool
	done   bool
}

type nodePool struct {
	key     string
	idle    []*tunnelConn
	live    int // sessions open (busy or idle), not counting a dial in flight
	dialing bool
	waiters []*poolWaiter
	dial    func() (penStream, error) // the latest requester's dial (its timeout and paths)
}

type sessionPool struct {
	dialFn      tunnelDialFunc
	maxLive     int
	maxIdle     int
	idleTimeout time.Duration
	busyGrace   time.Duration
	now         func() time.Time

	dials atomic.Int64

	mu    sync.Mutex
	epoch uint64
	nodes map[string]*nodePool
}

func newSessionPool(dial tunnelDialFunc) *sessionPool {
	return &sessionPool{
		dialFn:      dial,
		maxLive:     tunnelPoolMaxLive,
		maxIdle:     tunnelPoolMaxIdle,
		idleTimeout: tunnelPoolIdleTimeout,
		busyGrace:   tunnelPoolBusyGrace,
		now:         time.Now,
		nodes:       map[string]*nodePool{},
	}
}

func tunnelPoolKey(id *mobile.Identity, node *mobile.Node, service string) string {
	return id.NoisePub() + "|" + node.NodeID() + "|" + node.NoisePub() + "|" + service
}

// acquire returns a session for key: an idle one (reused), the result of a dial, or one another request released.
// fresh skips idle sessions and may dial at once (a retry after a reused session turned out dead). stop abandons the
// wait.
func (p *sessionPool) acquire(key string, fresh bool, stop <-chan struct{}, dial func() (penStream, error)) (*tunnelConn, bool, error) {
	p.mu.Lock()
	np := p.nodes[key]
	if np == nil {
		np = &nodePool{key: key}
		p.nodes[key] = np
	}
	np.dial = dial
	if !fresh {
		if c := p.takeIdleLocked(np); c != nil {
			p.mu.Unlock()
			return c, true, nil
		}
	}
	w := &poolWaiter{ch: make(chan poolResult, 1), urgent: fresh}
	np.waiters = append(np.waiters, w)
	p.maybeDialLocked(np)
	p.mu.Unlock()

	var graceC <-chan time.Time
	if !fresh {
		grace := time.NewTimer(p.busyGrace)
		defer grace.Stop()
		graceC = grace.C
	}
	for {
		select {
		case r := <-w.ch:
			return r.c, r.reused, r.err
		case <-graceC:
			graceC = nil
			p.mu.Lock()
			if !w.done {
				w.urgent = true
				p.maybeDialLocked(np)
			}
			p.mu.Unlock()
		case <-stop:
			p.mu.Lock()
			if !w.done {
				w.done = true
				np.removeWaiter(w)
				p.gcLocked(np)
				p.mu.Unlock()
				return nil, false, errPoolCancelled
			}
			p.mu.Unlock()
			if r := <-w.ch; r.c != nil {
				// Handed over just as this request gave up: it is unused, so it goes back for the next one.
				r.c.reusable = true
				p.release(r.c)
			}
			return nil, false, errPoolCancelled
		}
	}
}

func (np *nodePool) removeWaiter(w *poolWaiter) {
	for i, x := range np.waiters {
		if x == w {
			np.waiters = append(np.waiters[:i], np.waiters[i+1:]...)
			return
		}
	}
}

// maybeDialLocked starts the node's one dial when a waiter needs it: nothing is open, or a waiter waited out the busy
// grace, and the node is below its session cap.
func (p *sessionPool) maybeDialLocked(np *nodePool) {
	if np.dialing || np.live >= p.maxLive || np.dial == nil {
		return
	}
	need := false
	for _, w := range np.waiters {
		if !w.done && (np.live == 0 || w.urgent) {
			need = true
			break
		}
	}
	if !need {
		return
	}
	np.dialing = true
	epoch := p.epoch
	dial := np.dial
	p.dials.Add(1)
	go func() {
		s, err := dial()
		p.mu.Lock()
		defer p.mu.Unlock()
		np.dialing = false
		if err != nil {
			if np.live == 0 {
				// One dial answers every request waiting on it: a node that is offline fails them all at once.
				for _, w := range np.waiters {
					if !w.done {
						w.done = true
						w.ch <- poolResult{err: err}
					}
				}
				np.waiters = nil
			}
			p.gcLocked(np)
			return
		}
		c := newTunnelConn(s)
		c.np = np
		c.epoch = epoch
		np.live++
		if !p.handLocked(np, c, false) {
			p.putIdleLocked(np, c)
		}
		p.maybeDialLocked(np)
	}()
}

// handLocked gives c to the oldest waiter, if any.
func (p *sessionPool) handLocked(np *nodePool, c *tunnelConn, reused bool) bool {
	for len(np.waiters) > 0 {
		w := np.waiters[0]
		np.waiters = np.waiters[1:]
		if w.done {
			continue
		}
		w.done = true
		w.ch <- poolResult{c: c, reused: reused}
		return true
	}
	return false
}

// release returns c after an exchange: to a waiting request or the idle list when the exchange left it reusable,
// otherwise it closes it.
func (p *sessionPool) release(c *tunnelConn) {
	np := c.np
	if np == nil {
		_ = c.Close()
		return
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if !c.reusable || c.epoch != p.epoch || !c.healthy() {
		p.dropLocked(np, c)
		p.maybeDialLocked(np)
		p.gcLocked(np)
		return
	}
	c.reusable = false
	if p.handLocked(np, c, true) {
		return
	}
	p.putIdleLocked(np, c)
}

func (p *sessionPool) dropLocked(np *nodePool, c *tunnelConn) {
	np.live--
	go c.Close()
}

func (p *sessionPool) putIdleLocked(np *nodePool, c *tunnelConn) {
	if c.epoch != p.epoch || len(np.idle) >= p.maxIdle {
		p.dropLocked(np, c)
		p.gcLocked(np)
		return
	}
	c.idleAt = p.now()
	c.idleGen++
	gen := c.idleGen
	np.idle = append(np.idle, c)
	c.idleTimer = time.AfterFunc(p.idleTimeout, func() {
		p.mu.Lock()
		defer p.mu.Unlock()
		if c.idleGen != gen || !np.removeIdle(c) {
			return
		}
		p.dropLocked(np, c)
		p.gcLocked(np)
	})
}

func (np *nodePool) removeIdle(c *tunnelConn) bool {
	for i, x := range np.idle {
		if x == c {
			np.idle = append(np.idle[:i], np.idle[i+1:]...)
			return true
		}
	}
	return false
}

// takeIdleLocked pops the newest idle session that still looks alive, closing the ones that do not.
func (p *sessionPool) takeIdleLocked(np *nodePool) *tunnelConn {
	for len(np.idle) > 0 {
		c := np.idle[len(np.idle)-1]
		np.idle = np.idle[:len(np.idle)-1]
		c.idleGen++
		if c.idleTimer != nil {
			c.idleTimer.Stop()
		}
		if p.idleFreshLocked(c) {
			return c
		}
		p.dropLocked(np, c)
	}
	return nil
}

// idleFreshLocked is the health check before reuse: within the idle timeout by both clocks (a timer does not fire while
// the app is suspended, so the age is checked here too), no device sleep in between, and a stream still open.
func (p *sessionPool) idleFreshLocked(c *tunnelConn) bool {
	now := p.now()
	mono := now.Sub(c.idleAt)
	wall := now.Round(0).Sub(c.idleAt.Round(0))
	if mono < 0 || wall < 0 || mono >= p.idleTimeout || wall >= p.idleTimeout {
		return false
	}
	if wall-mono > tunnelPoolSleepGap {
		return false
	}
	return c.epoch == p.epoch && c.healthy()
}

func (p *sessionPool) gcLocked(np *nodePool) {
	if np.live == 0 && !np.dialing && len(np.waiters) == 0 && len(np.idle) == 0 && p.nodes[np.key] == np {
		delete(p.nodes, np.key)
	}
}

func (p *sessionPool) evict() int {
	p.mu.Lock()
	defer p.mu.Unlock()
	p.epoch++
	n := 0
	for _, np := range p.nodes {
		for _, c := range np.idle {
			c.idleGen++
			if c.idleTimer != nil {
				c.idleTimer.Stop()
			}
			p.dropLocked(np, c)
			n++
		}
		np.idle = nil
		p.gcLocked(np)
	}
	return n
}

// exchange runs one HTTP exchange for (id, node, service) on a pooled session. A reused session that fails before the
// host sent a byte (it died while idle: the OS killed its socket in background, or the host closed it) is replaced by a
// fresh dial once, when retry allows it for that failure. o's cancellation closes the session in use.
func (p *sessionPool) exchange(
	o *Op,
	id *mobile.Identity,
	node *mobile.Node,
	service string,
	timeoutMs int,
	touch func(),
	retry func(c *tunnelConn) bool,
	run func(c *tunnelConn) (any, error),
) openResult {
	key := tunnelPoolKey(id, node, service)
	dial := func() (penStream, error) { return p.dialFn(id, node, service, timeoutMs) }
	for attempt := 0; ; attempt++ {
		c, reused, err := p.acquire(key, attempt > 0, o.stopped, dial)
		if err != nil {
			return openResult{err: err}
		}
		if touch != nil {
			touch()
		}
		if !o.attach(c) {
			c.reusable = false
			p.release(c)
			return openResult{err: errors.New("cancelled")}
		}
		c.begin()
		v, runErr := run(c)
		if !o.detach(c) {
			// The op was cancelled meanwhile and its close of c may still be running.
			c.reusable = false
		}
		retryable := runErr != nil && reused && attempt == 0 && !c.timedOut && !c.gotResponseBytes() && retry(c)
		p.release(c)
		if retryable && !o.isStopped() {
			continue
		}
		if runErr != nil {
			return openResult{err: runErr}
		}
		return openResult{value: v}
	}
}

func (s *streamIO) idleOK() bool {
	return len(s.pending) == 0 && !s.stream.Ended() && !s.stream.Unread()
}
