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

/// decide with this host's member list naming node A "Mac mini".
fn d(bindings: &Bindings, alerts: &IdentityAlerts, node: &str, device: &str) -> Decision {
    decide(bindings, alerts, node, &hello(device), T, |n| {
        (n == A).then(|| "Mac mini".to_owned())
    })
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
/// alert naming the refused node with fixed text and the host-known holder, never the peer's name; nothing rebinds.
#[test]
fn a_device_id_held_by_another_node_is_refused_with_an_identity_alert() {
    let (bindings, alerts) = (Bindings::in_memory(), IdentityAlerts::default());
    assert_eq!(
        d(&bindings, &alerts, A, "device-x"),
        Decision::Link(hello("device-x").machine)
    );
    assert_eq!(
        d(&bindings, &alerts, B, "device-x"),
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
    let holder = list[0].holder.as_ref().unwrap();
    assert_eq!(
        (holder.node_id.as_str(), holder.name.as_str()),
        ("device-x", "Mac mini"),
        "from this host's list"
    );
    assert!(!serde_json::to_string(&list[0]).unwrap().contains("chosen"));
    // a node that comes back with another device id is refused too (no holder: that id is unbound)
    assert_eq!(
        d(&bindings, &alerts, A, "device-y"),
        Decision::Refused(Refusal::NodeChanged {
            before: "device-x".into()
        })
    );
}

/// Owner rule: "Forget device" clears the binding and the machine pairs again on its next hello; only its own node
/// may take it back during the hold. forget never moves a device id; a refused node id is not a device id.
#[tokio::test]
async fn forget_then_the_next_hello_pairs_again() {
    let (bindings, alerts) = (
        Arc::new(Bindings::in_memory()),
        Arc::new(IdentityAlerts::default()),
    );
    let pen = links(bindings.clone(), alerts.clone());
    d(&bindings, &alerts, A, "device-x");
    d(&bindings, &alerts, B, "device-x");
    assert!(!pen.forget(B), "a refused Pen node id is not a device id");
    assert!(pen.forget("device-x"));
    assert_eq!(bindings.device_of(A), None);
    assert_eq!(
        d(&bindings, &alerts, B, "device-x"),
        Decision::Refused(Refusal::DeviceHeld { holder: A.into() })
    );
    assert_eq!(
        d(&bindings, &alerts, A, "device-x"),
        Decision::Link(hello("device-x").machine),
        "re-paired"
    );
    assert!(!pen.forget("never-seen"));
}

/// trust_machine: moves the device id the person saw to the refused node, only while that is still what the node
/// claims and another node still holds it; the former holder is refused afterwards.
#[tokio::test]
async fn trust_moves_the_device_only_on_current_information() {
    let (bindings, alerts) = (
        Arc::new(Bindings::in_memory()),
        Arc::new(IdentityAlerts::default()),
    );
    let pen = links(bindings.clone(), alerts.clone());
    d(&bindings, &alerts, A, "device-x");
    d(&bindings, &alerts, B, "device-x");
    assert_eq!(
        pen.trust(B, "device-other"),
        Trust::Changed,
        "not what it claims"
    );
    assert_eq!(pen.trust(A, "device-x"), Trust::NoAlert);
    assert_eq!(pen.trust(B, "device-x"), Trust::Done);
    assert!(pen.alerts().is_empty());
    assert_eq!(bindings.device_of(B).as_deref(), Some("device-x"));
    assert_eq!(
        d(&bindings, &alerts, A, "device-x"),
        Decision::Refused(Refusal::DeviceHeld { holder: B.into() })
    );
    assert_eq!(pen.trust(B, "device-x"), Trust::NoAlert, "already trusted");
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
