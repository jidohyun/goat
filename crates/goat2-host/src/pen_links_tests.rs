use super::*;
use goat2_contracts::MeshHello;

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
const T: &str = "2026-11-30T00:00:00Z";

fn hello(device: &str) -> PeerHello {
    PeerHello {
        hello: MeshHello {
            protocol_version: 1,
            min_protocol_version: 1,
            capabilities: vec!["cards".into()],
            host_version: "1".into(),
        },
        machine: serde_json::from_value(
            serde_json::json!({"nodeId": device, "name": "Peer's chosen name"}),
        )
        .unwrap(),
    }
}

fn links(bindings: Arc<Bindings>, alerts: Arc<IdentityAlerts>) -> Arc<PenLinks> {
    PenLinks::new(
        PenNode::locate(
            Some("/nonexistent/pen"),
            Path::new("/"),
            Path::new("/"),
            PenChannel::Dev,
        ),
        PathBuf::from("/nonexistent/goat2-dev-pen"),
        "self".into(),
        RemoteLinks::new(),
        bindings,
        alerts,
    )
}

/// Owner rule: a hello whose device id is bound to another Pen node is refused (no link) and raises an identity
/// alert naming the refused node with fixed text, never the peer's name or claimed device id; nothing is rebound.
#[test]
fn a_device_id_held_by_another_node_is_refused_with_an_identity_alert() {
    let (bindings, alerts) = (Bindings::in_memory(), IdentityAlerts::default());
    assert_eq!(
        decide(&bindings, &alerts, A, &hello("device-x"), T),
        Decision::Link(hello("device-x").machine)
    );
    assert_eq!(
        decide(&bindings, &alerts, B, &hello("device-x"), T),
        Decision::Refused(Refusal::DeviceHeld { holder: A.into() })
    );
    assert_eq!(
        bindings.device_of(A).as_deref(),
        Some("device-x"),
        "never rebound"
    );
    assert_eq!(bindings.device_of(B), None);
    let list = alerts.list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].kind, FleetAlertKind::Identity);
    assert_eq!(
        (
            list[0].machine.node_id.as_str(),
            list[0].machine.name.as_str()
        ),
        (B, UNKNOWN_MACHINE)
    );
    assert_eq!(list[0].key, format!("{B}:identity"));
    let text = serde_json::to_string(&list[0]).unwrap();
    assert!(
        !text.contains("device-x") && !text.contains("chosen"),
        "{text}"
    );
    // a node that comes back with another device id is refused too
    assert_eq!(
        decide(&bindings, &alerts, A, &hello("device-y"), T),
        Decision::Refused(Refusal::NodeChanged {
            before: "device-x".into()
        })
    );
}

/// Owner rule: "Forget device" clears the binding so the machine pairs again. On an identity alert (the refused
/// node), the person trusts that node: the device id is bound to it at once and the former holder is refused. On a
/// machine row (a device id), the binding goes and only its own node may bind it again during the hold, so a refused
/// node still dialing cannot take it in the gap.
#[tokio::test]
async fn forget_then_the_next_hello_pairs_again() {
    let (bindings, alerts) = (
        Arc::new(Bindings::in_memory()),
        Arc::new(IdentityAlerts::default()),
    );
    let pen = links(bindings.clone(), alerts.clone());
    decide(&bindings, &alerts, A, &hello("device-x"), T);
    decide(&bindings, &alerts, B, &hello("device-x"), T);
    assert_eq!(pen.alerts().len(), 1);
    assert!(pen.forget(B), "the alert's node id");
    assert!(pen.alerts().is_empty());
    assert_eq!(
        bindings.device_of(B).as_deref(),
        Some("device-x"),
        "trusted at once"
    );
    assert_eq!(
        decide(&bindings, &alerts, B, &hello("device-x"), T),
        Decision::Link(hello("device-x").machine)
    );
    assert_eq!(
        decide(&bindings, &alerts, A, &hello("device-x"), T),
        Decision::Refused(Refusal::DeviceHeld { holder: B.into() }),
        "the former holder is refused now"
    );
    // a machine row's device id: only its own node may bind it again during the hold
    alerts.clear(A);
    assert!(pen.forget("device-x"));
    assert_eq!(bindings.device_of(B), None);
    assert_eq!(
        decide(&bindings, &alerts, A, &hello("device-x"), T),
        Decision::Refused(Refusal::DeviceHeld { holder: B.into() })
    );
    assert_eq!(
        decide(&bindings, &alerts, B, &hello("device-x"), T),
        Decision::Link(hello("device-x").machine)
    );
    assert!(!pen.forget("never-seen"));
}

/// The table lives in the mesh cache file: a binding survives a restart, unknown fields of the file are kept.
#[test]
fn bindings_persist_in_the_mesh_cache_and_keep_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("mesh")).unwrap();
    std::fs::write(
        dir.path().join("mesh/cache.json"),
        r#"{"machines":[],"future":1}"#,
    )
    .unwrap();
    let bindings = Bindings::load(dir.path());
    bindings.check_and_bind("device-x", A, T).unwrap();
    let again = Bindings::load(dir.path());
    assert_eq!(again.device_of(A).as_deref(), Some("device-x"));
    let raw: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("mesh/cache.json")).unwrap())
            .unwrap();
    assert_eq!(raw["future"], 1);
}
