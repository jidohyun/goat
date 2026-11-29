//! The loopback listener a program registers with its Pen 2 node: every accepted connection is proved
//! (proof.rs) before anything else reads it, within the program's limits (pen/protocol/CONTRACT.md "Local
//! delivery", rules for the program): at most 16 connections in the handshake at once, the 17th closed at
//! accept; after the proof at most 32 live connections per calling node id and 128 in total, extras
//! closed at once. Ported from v1 `apps/server/src/pen/penHandshake.ts` callers @ 916b5ccc1b2 (v1 ran
//! the proof per connection without these caps). The idle rule (120 s with no open request and no
//! WebSocket) needs the HTTP layer and stays with the consumer, which holds the [`Delivery`] for as long
//! as the connection lives.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, mpsc, watch};

use super::proof::{DeliveryPin, prove_delivery};
use super::service::ServiceIdentity;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub handshakes: usize,
    pub per_node: usize,
    pub total: usize,
}

const LIMITS: Limits = Limits {
    handshakes: 16,
    per_node: 32,
    total: 128,
};

/// One proved connection: the caller, the stream, and the caller's bytes that came with line 3. Its
/// live place is freed when it is dropped.
#[derive(Debug)]
pub struct Delivery {
    pub identity: ServiceIdentity,
    pub stream: TcpStream,
    pub rest: Vec<u8>,
    _slot: LiveSlot,
}

/// A running listener. `port` is what the program registers; dropping it stops accepting.
pub struct DeliveryListener {
    pub port: u16,
    pub deliveries: mpsc::Receiver<Delivery>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for DeliveryListener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Binds `127.0.0.1:0` and proves every connection against the current pin. The pin is a watch so the
/// host can follow its node into another mesh without re-binding.
pub async fn listen_deliveries(
    pin: watch::Receiver<DeliveryPin>,
) -> std::io::Result<DeliveryListener> {
    listen_with(pin, LIMITS).await
}

pub(crate) async fn listen_with(
    pin: watch::Receiver<DeliveryPin>,
    limits: Limits,
) -> std::io::Result<DeliveryListener> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let (tx, deliveries) = mpsc::channel(limits.total);
    let task = tokio::spawn(accept_loop(listener, pin, limits, tx));
    Ok(DeliveryListener {
        port,
        deliveries,
        task,
    })
}

async fn accept_loop(
    listener: TcpListener,
    pin: watch::Receiver<DeliveryPin>,
    limits: Limits,
    tx: mpsc::Sender<Delivery>,
) {
    let handshakes = Arc::new(Semaphore::new(limits.handshakes));
    let live = Arc::new(Mutex::new(Live::default()));
    loop {
        let (mut stream, accepted) = match listener.accept().await {
            Ok((s, _)) => (s, tokio::time::Instant::now()),
            // EMFILE and the like: give the process a moment instead of spinning on accept.
            Err(_) => {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                continue;
            }
        };
        if tx.is_closed() {
            return;
        }
        let Ok(permit) = handshakes.clone().try_acquire_owned() else {
            continue; // the 17th: closed at accept
        };
        let pin = pin.borrow().clone();
        let (live, tx) = (live.clone(), tx.clone());
        tokio::spawn(async move {
            let proved = prove_delivery(&mut stream, &pin, accepted).await;
            drop(permit);
            let Ok(proved) = proved else { return }; // closed with no reply
            let Some(slot) = LiveSlot::take(&live, &proved.identity.caller.node_id, limits) else {
                return; // over a live cap: closed at once
            };
            let _ = tx
                .send(Delivery {
                    identity: proved.identity,
                    stream,
                    rest: proved.rest,
                    _slot: slot,
                })
                .await;
        });
    }
}

#[derive(Default)]
struct Live {
    total: usize,
    per_node: HashMap<String, usize>,
}

/// One live place, counted per calling node id and in total; freed on drop.
#[derive(Debug)]
struct LiveSlot {
    live: Arc<Mutex<Live>>,
    node: String,
}

impl LiveSlot {
    fn take(live: &Arc<Mutex<Live>>, node: &str, limits: Limits) -> Option<LiveSlot> {
        let mut l = live.lock().expect("live counts");
        let n = l.per_node.get(node).copied().unwrap_or(0);
        if l.total >= limits.total || n >= limits.per_node {
            return None;
        }
        l.total += 1;
        l.per_node.insert(node.to_owned(), n + 1);
        Some(LiveSlot {
            live: live.clone(),
            node: node.to_owned(),
        })
    }
}

impl Drop for LiveSlot {
    fn drop(&mut self) {
        let mut l = self.live.lock().expect("live counts");
        l.total -= 1;
        if let Some(n) = l.per_node.get_mut(&self.node) {
            *n -= 1;
            if *n == 0 {
                l.per_node.remove(&self.node);
            }
        }
    }
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Live({})", self.total)
    }
}

#[cfg(test)]
#[path = "listener_tests.rs"]
mod tests;
