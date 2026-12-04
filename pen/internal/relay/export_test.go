package relay

import "time"

// TunnelRetryAfter is when t probes relayURL again (zero when never refused).
func TunnelRetryAfter(t *Tunnels, relayURL string) time.Time {
	t.mu.Lock()
	defer t.mu.Unlock()
	if st := t.relays[relayURL]; st != nil {
		return st.retryAfter
	}
	return time.Time{}
}
