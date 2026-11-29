//! When and how many remote machines this host dials: v1's establishment gate (4 setups at a time, each slot held
//! at most 5 s, direct routes ahead of relayed ones) and v1's jittered retry delay (1 s doubling to 5 min; 125-250 ms
//! for the first retry of a connection that was up). Ported from v1
//! `packages/client-runtime/src/connection/establishmentGate.ts:15-122` and `loopbackHost.ts:17-85` (retryDelayMs,
//! remote branch) @ 916b5ccc1b2. The PRD's wake rule ("at most 4 remotes at once, jittered", perf.md #14
//! invariant 3) is these two together: every remote retries after its own jittered delay and then waits for a slot.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::oneshot;

const RETRY_BASE: Duration = Duration::from_millis(1_000);
const RETRY_MAX: Duration = Duration::from_millis(300_000);

/// v1 retryDelayMs for a remote host (loopbackHost.ts:66-85): failure n waits between half and all of
/// min(5 min, 1 s x 2^(n+1)), placed by `random` (0..=1, clamped; NaN counts as 0). The first retry of a
/// connection that was established waits 125-250 ms.
pub fn retry_delay(failures: f64, random: f64, established: bool) -> Duration {
    let step = if failures.is_nan() || failures <= 0.0 {
        0
    } else if failures >= 9.0 {
        9
    } else {
        failures.trunc() as u32
    };
    let r = if random.is_nan() {
        0.0
    } else {
        random.clamp(0.0, 1.0)
    };
    if established && step == 0 {
        return Duration::from_millis((125.0 + 125.0 * r).round() as u64);
    }
    let ceiling = RETRY_MAX.min(RETRY_BASE * 2u32.pow(step + 1)).as_millis() as f64;
    Duration::from_millis((ceiling / 2.0 + ceiling / 2.0 * r).round() as u64)
}

/// v1 EstablishmentPriority: a remote reached directly sets up before one reached only through a relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DialRank {
    Direct,
    Relayed,
}

/// v1 ENVIRONMENT_SLOTS (establishmentGate.ts:107): 4 setups at a time, each slot held at most 5 s.
pub const DIAL_SLOTS: usize = 4;
pub const DIAL_HOLD: Duration = Duration::from_secs(5);

/// Grants dial slots in rank order, first come first served within a rank.
#[derive(Clone)]
pub struct DialGate {
    state: Arc<Mutex<GateState>>,
    hold: Duration,
}

struct GateState {
    available: usize,
    waiters: VecDeque<(DialRank, oneshot::Sender<DialSlot>)>,
    in_flight: usize,
    max_in_flight: usize,
}

impl Default for DialGate {
    fn default() -> Self {
        Self::new(DIAL_SLOTS, DIAL_HOLD)
    }
}

impl DialGate {
    pub fn new(slots: usize, hold: Duration) -> Self {
        DialGate {
            state: Arc::new(Mutex::new(GateState {
                available: slots,
                waiters: VecDeque::new(),
                in_flight: 0,
                max_in_flight: 0,
            })),
            hold,
        }
    }

    /// Waits for a slot. Dropping this future while it waits gives up its place; a slot granted to a dropped
    /// waiter passes on to the next one (establishmentGate.ts:51-59).
    pub async fn admit(&self, rank: DialRank) -> DialSlot {
        let rx = {
            let mut s = self.state.lock().expect("dial gate");
            if s.available > 0 {
                s.available -= 1;
                drop(s);
                return self.grant();
            }
            let (tx, rx) = oneshot::channel();
            let at = s
                .waiters
                .iter()
                .position(|(r, _)| *r > rank)
                .unwrap_or(s.waiters.len());
            s.waiters.insert(at, (rank, tx));
            rx
        };
        rx.await.expect("the gate outlives its waiters")
    }

    /// The most slots ever held at once (for /debug/mesh: "at most 4 dials in flight").
    pub fn max_in_flight(&self) -> usize {
        self.state.lock().expect("dial gate").max_in_flight
    }

    pub fn in_flight(&self) -> usize {
        self.state.lock().expect("dial gate").in_flight
    }

    fn grant(&self) -> DialSlot {
        {
            let mut s = self.state.lock().expect("dial gate");
            s.in_flight += 1;
            s.max_in_flight = s.max_in_flight.max(s.in_flight);
        }
        let freed = Arc::new(AtomicBool::new(false));
        // The hold limit: a remote that never answers delays the queue by 5 s at most (establishmentGate.ts:96-103).
        let (gate, flag, hold) = (self.clone(), freed.clone(), self.hold);
        tokio::spawn(async move {
            tokio::time::sleep(hold).await;
            if !flag.swap(true, Ordering::AcqRel) {
                gate.free();
            }
        });
        DialSlot {
            gate: self.clone(),
            freed,
        }
    }

    /// One slot back: straight to the next live waiter, or to the pool when nobody waits.
    fn free(&self) {
        self.state.lock().expect("dial gate").in_flight -= 1;
        loop {
            let next = {
                let mut s = self.state.lock().expect("dial gate");
                match s.waiters.pop_front() {
                    None => {
                        s.available += 1;
                        return;
                    }
                    Some((_, tx)) => tx,
                }
            };
            match next.send(self.grant()) {
                Ok(()) => return,
                // That waiter gave up: take the slot back here (its drop and timer then do nothing) and try
                // the next one.
                Err(slot) => {
                    slot.freed.store(true, Ordering::Release);
                    self.state.lock().expect("dial gate").in_flight -= 1;
                }
            }
        }
    }
}

/// A held dial slot. Dropping it (the dial finished or failed) or the hold limit frees it, whichever comes first.
pub struct DialSlot {
    gate: DialGate,
    freed: Arc<AtomicBool>,
}

impl Drop for DialSlot {
    fn drop(&mut self) {
        if !self.freed.swap(true, Ordering::AcqRel) {
            self.gate.free();
        }
    }
}

#[cfg(test)]
#[path = "connect_tests.rs"]
mod tests;
