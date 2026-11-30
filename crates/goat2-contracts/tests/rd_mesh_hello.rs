//! R-D real remote links (lane C review, 2026-11-30): the peer stream's mesh_hello frame and the host's disk-only
//! device id -> Pen node bindings.

use goat2_contracts::{HostFrame, MeshCache};
use serde_json::{Value, json};

fn binding(device: &str, node: &str) -> Value {
    json!({"deviceId": device, "penNodeId": node, "firstSeenAt": "2026-11-30T00:00:00Z"})
}

/// Sorted by deviceId and one binding per Pen node: serde refuses both, without echoing ids. JSON Schema cannot say
/// either (uniqueItems compares whole items), so these live here rather than in fixtures/invalid.
#[test]
fn bindings_are_sorted_and_hold_each_node_once() {
    let a = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
    let b = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
    for bindings in [
        json!([binding("device-b", b), binding("device-a", a)]),
        json!([binding("device-a", a), binding("device-b", a)]),
        json!([binding("device-a", a), binding("device-a", b)]),
    ] {
        let err =
            serde_json::from_value::<MeshCache>(json!({"machines": [], "bindings": bindings}))
                .unwrap_err()
                .to_string();
        assert!(err.contains("invalid mesh bindings"), "{err}");
        assert!(!err.contains("device-"), "{err}");
    }
    let ok: MeshCache = serde_json::from_value(
        json!({"machines": [], "bindings": [binding("device-a", a), binding("device-b", b)]}),
    )
    .unwrap();
    assert_eq!(ok.bindings.len(), 2);
    // absent when empty: today's files stay byte-identical
    let empty: MeshCache = serde_json::from_value(json!({"machines": []})).unwrap();
    assert_eq!(serde_json::to_string(&empty).unwrap(), r#"{"machines":[]}"#);
}

/// The frame round-trips byte for byte and today's frames are unchanged by it.
#[test]
fn mesh_hello_round_trips_and_leaves_other_frames_alone() {
    let text = r#"{"type":"mesh_hello","hello":{"protocolVersion":1,"minProtocolVersion":1,"capabilities":["text_append_replace"],"hostVersion":"1"},"machine":{"nodeId":"machine-a","name":"Machine A"}}"#;
    let frame: HostFrame = serde_json::from_str(text).unwrap();
    assert_eq!(serde_json::to_string(&frame).unwrap(), text);
    let ping = r#"{"type":"ping","at":"2026-11-30T00:00:00Z"}"#;
    assert_eq!(
        serde_json::to_string(&serde_json::from_str::<HostFrame>(ping).unwrap()).unwrap(),
        ping
    );
}
