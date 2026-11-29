use std::time::Duration;

use hmac::{Hmac, Mac as _};
use sha2::Sha256;
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};

use super::*;
use crate::pen::{PenChannel, ServiceKey, decode_key32, encode_key32};

const MESH: &str = "mmmmmmmmmmmmmmmmmmmmmmmmmm";
const SELF: &str = "ssssssssssssssssssssssssss";
const KEY_PUB: &str = "REREREREREREREREREREREREREREREREREREREREREQ";

fn pin() -> DeliveryPin {
    DeliveryPin {
        channel: PenChannel::Release,
        key: ServiceKey::from_bytes([7; 32]),
        name: "goat2".into(),
        mesh: MESH.into(),
        self_id: SELF.into(),
    }
}

/// The node's side of one delivery for caller `node` (26 lowercase letters): returns the connection
/// after line 3, or None when the program closed it first.
async fn deliver(port: u16, node: &str) -> Option<BufReader<TcpStream>> {
    let mut s = BufReader::new(TcpStream::connect(("127.0.0.1", port)).await.unwrap());
    let nd = [9u8; 32];
    s.get_mut()
        .write_all(format!("PENSVC/1 {}\n", encode_key32(&nd)).as_bytes())
        .await
        .ok()?;
    let mut line2 = String::new();
    if s.read_line(&mut line2).await.ok()? == 0 {
        return None;
    }
    let ng = decode_key32(&line2[..43]).unwrap();
    let j = format!(
        r#"{{"v":1,"mesh":"{MESH}","self":"{SELF}","caller":{{"nodeId":"{node}","signPub":"{KEY_PUB}","noisePub":"{KEY_PUB}","name":"n1"}},"stream":"goat2"}}"#
    );
    let mut h = <Hmac<Sha256>>::new_from_slice(&[7; 32]).unwrap();
    for p in [b"goat2-pen-svc/1 pen".as_slice(), &nd, &ng, j.as_bytes()] {
        h.update(p);
    }
    let b: [u8; 32] = h.finalize().into_bytes().into();
    s.get_mut()
        .write_all(format!("{j} {}\n", encode_key32(&b)).as_bytes())
        .await
        .ok()?;
    Some(s)
}

async fn closed(s: &mut BufReader<TcpStream>) -> bool {
    let mut b = [0u8; 1];
    matches!(
        tokio::time::timeout(Duration::from_secs(2), s.read(&mut b)).await,
        Ok(Ok(0)) | Ok(Err(_))
    )
}

fn node(c: char) -> String {
    std::iter::repeat_n(c, 26).collect()
}

#[tokio::test]
async fn a_proved_delivery_arrives_with_its_caller_and_frees_its_place_when_dropped() {
    let (_pin_tx, pin_rx) = watch::channel(pin());
    let limits = Limits {
        handshakes: 4,
        per_node: 1,
        total: 4,
    };
    let mut l = listen_with(pin_rx, limits).await.unwrap();
    let _a = deliver(l.port, &node('a')).await.unwrap();
    let d = l.deliveries.recv().await.unwrap();
    assert_eq!(d.identity.caller.node_id, node('a'));
    // a second live connection from the same node is over its cap: closed at once
    let mut over = deliver(l.port, &node('a')).await.unwrap();
    assert!(closed(&mut over).await);
    drop(d);
    let _again = deliver(l.port, &node('a')).await.unwrap();
    assert_eq!(
        l.deliveries.recv().await.unwrap().identity.caller.node_id,
        node('a')
    );
}

#[tokio::test]
async fn the_total_cap_holds_across_callers() {
    let (_pin_tx, pin_rx) = watch::channel(pin());
    let limits = Limits {
        handshakes: 4,
        per_node: 2,
        total: 2,
    };
    let mut l = listen_with(pin_rx, limits).await.unwrap();
    let _a = deliver(l.port, &node('a')).await.unwrap();
    let _b = deliver(l.port, &node('b')).await.unwrap();
    let held = [
        l.deliveries.recv().await.unwrap(),
        l.deliveries.recv().await.unwrap(),
    ];
    let mut over = deliver(l.port, &node('c')).await.unwrap();
    assert!(closed(&mut over).await);
    drop(held);
}

#[tokio::test]
async fn a_connection_past_the_handshake_cap_is_closed_at_accept() {
    let (_pin_tx, pin_rx) = watch::channel(pin());
    let limits = Limits {
        handshakes: 2,
        per_node: 4,
        total: 4,
    };
    let l = listen_with(pin_rx, limits).await.unwrap();
    // two silent nodes hold both handshake places (no line 1 yet); accepts come off the backlog in order,
    // so the third is accepted after both
    let mut waiting = Vec::new();
    for _ in 0..2 {
        waiting.push(BufReader::new(
            TcpStream::connect(("127.0.0.1", l.port)).await.unwrap(),
        ));
    }
    let mut third = BufReader::new(TcpStream::connect(("127.0.0.1", l.port)).await.unwrap());
    assert!(closed(&mut third).await);
    for w in &mut waiting {
        let mut b = [0u8; 1];
        assert!(
            tokio::time::timeout(Duration::from_millis(50), w.read(&mut b))
                .await
                .is_err(),
            "still open"
        );
    }
}

#[tokio::test]
async fn a_wrong_proof_or_another_mesh_never_becomes_a_delivery() {
    let (pin_tx, pin_rx) = watch::channel(pin());
    let mut l = listen_with(pin_rx, LIMITS).await.unwrap();
    // the host followed its node into another mesh: the old mesh's line 3 is refused
    pin_tx.send_modify(|p| p.mesh = node('z'));
    let mut s = deliver(l.port, &node('a')).await.unwrap();
    assert!(closed(&mut s).await);
    assert!(l.deliveries.try_recv().is_err());
}
