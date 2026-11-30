//! Real remote links over Pen 2 (R-D S16; owner-approved design and trust rule, lane C contract 2026-11-30).
//!
//! For every other member of this host's mesh (the Pen snapshot is the address book: no URL from any UI or file),
//! the host dials that node's service `goat2` through the shared 4-slot gate, reads its mesh_hello and checks the
//! machine it names against the binding table (`MeshCache.bindings` in `<data dir>/mesh/cache.json`): the first Pen
//! node a device id arrives through keeps it (trust on first use). A hello whose device id another node holds, or a
//! node presenting a different device id than before, is refused (no link, no cards), logged with both node ids and
//! shown as a fleet alert of kind identity naming the refused node; nothing is ever rebound silently. Only a bound
//! machine is linked, under its bound device id. "Forget device" (R-E, the forget_machine command) drops a binding;
//! a member that leaves the mesh loses its binding, link and alert.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use goat2_contracts::{
    FleetAlert, FleetAlertKind, FleetAlertTone, MachineRef, MeshBinding, MeshCache,
};
use goat2_mesh::connect::DialRank;
use goat2_mesh::link::{CardSource, LinkError};
use goat2_mesh::pen::{PenChannel, PenNode, ServiceTarget, SnapshotMember, open_service};

use crate::remote_links::{HelloCheck, PeerHello, RemoteLinks, WsConn, read_hello, start_cards};

/// A refused node is tried again this much later (it stays refused until its binding is forgotten).
const REFUSED_RETRY: Duration = Duration::from_secs(60);

/// After "Forget device" on a bound machine, only the node that held it may bind it again for this long, so a
/// refused node still dialing cannot take the device id in the gap (lane C review of 6adafc66412, P2-2).
pub const FORGET_HOLD: Duration = Duration::from_secs(300);

/// The name an identity alert shows: never the name the refused peer sent.
pub const UNKNOWN_MACHINE: &str = "Unknown machine";

/// Why a hello was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The device id is bound to another Pen node.
    DeviceHeld { holder: String },
    /// This Pen node presented another device id before.
    NodeChanged { before: String },
    /// The table holds 1000 bindings; no binding is ever evicted.
    Full,
}

/// The binding table, kept in the mesh cache file (unknown fields kept on rewrite).
pub struct Bindings {
    path: Option<PathBuf>,
    cache: Mutex<MeshCache>,
    /// Device ids forgotten from a machine row: only their former node may bind them until the instant (memory only).
    held: Mutex<HashMap<String, (String, std::time::Instant)>>,
}

impl Bindings {
    /// Reads `<data dir>/mesh/cache.json` (a missing or unreadable file starts empty, logged).
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("mesh").join("cache.json");
        let cache = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                tracing::warn!("the mesh cache is not readable; starting with no machine bindings");
                empty()
            }),
            Err(_) => empty(),
        };
        Bindings {
            path: Some(path),
            cache: Mutex::new(cache),
            held: Mutex::new(HashMap::new()),
        }
    }

    /// A table kept in memory only (tests).
    pub fn in_memory() -> Self {
        Bindings {
            path: None,
            cache: Mutex::new(empty()),
            held: Mutex::new(HashMap::new()),
        }
    }

    pub fn node_of(&self, device: &str) -> Option<String> {
        let c = self.lock();
        c.bindings
            .iter()
            .find(|b| b.device_id == device)
            .map(|b| b.pen_node_id.clone())
    }

    pub fn device_of(&self, node: &str) -> Option<String> {
        let c = self.lock();
        c.bindings
            .iter()
            .find(|b| b.pen_node_id == node)
            .map(|b| b.device_id.clone())
    }

    /// Trust on first use: bind the device to this node, or say why not. Never rebinds.
    pub fn check_and_bind(&self, device: &str, node: &str, now: &str) -> Result<(), Refusal> {
        {
            let mut held = self.held.lock().unwrap_or_else(|p| p.into_inner());
            held.retain(|_, (_, until)| *until > std::time::Instant::now());
            if let Some((holder, _)) = held.get(device)
                && holder != node
            {
                return Err(Refusal::DeviceHeld {
                    holder: holder.clone(),
                });
            }
        }
        let mut c = self.lock();
        if let Some(b) = c.bindings.iter().find(|b| b.device_id == device) {
            return if b.pen_node_id == node {
                Ok(())
            } else {
                Err(Refusal::DeviceHeld {
                    holder: b.pen_node_id.clone(),
                })
            };
        }
        if let Some(b) = c.bindings.iter().find(|b| b.pen_node_id == node) {
            return Err(Refusal::NodeChanged {
                before: b.device_id.clone(),
            });
        }
        if c.bindings.len() >= 1000 {
            return Err(Refusal::Full);
        }
        let binding: MeshBinding = serde_json::from_value(serde_json::json!({
            "deviceId": device, "penNodeId": node, "firstSeenAt": now
        }))
        .map_err(|_| Refusal::Full)?;
        let at = c
            .bindings
            .partition_point(|b| b.device_id.as_str() < device);
        c.bindings.insert(at, binding);
        self.save(&c);
        Ok(())
    }

    /// Drop the binding of this device id (a machine row's "Forget device"); for [FORGET_HOLD] only the node that
    /// held it may bind it again. True when there was one.
    pub fn forget_device(&self, device: &str) -> bool {
        let mut c = self.lock();
        let Some(at) = c.bindings.iter().position(|b| b.device_id == device) else {
            return false;
        };
        let node = c.bindings.remove(at).pen_node_id;
        self.save(&c);
        self.held.lock().unwrap_or_else(|p| p.into_inner()).insert(
            device.to_owned(),
            (node, std::time::Instant::now() + FORGET_HOLD),
        );
        true
    }

    /// The person trusts a refused node (its identity alert's "Forget device"): the device id it claimed is bound to it
    /// now, replacing the node that held it.
    pub fn rebind(&self, device: &str, node: &str, now: &str) -> bool {
        let mut c = self.lock();
        c.bindings
            .retain(|b| b.device_id != device && b.pen_node_id != node);
        let Ok(binding) = serde_json::from_value::<MeshBinding>(serde_json::json!({
            "deviceId": device, "penNodeId": node, "firstSeenAt": now
        })) else {
            return false;
        };
        let at = c
            .bindings
            .partition_point(|b| b.device_id.as_str() < device);
        c.bindings.insert(at, binding);
        self.save(&c);
        self.held
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(device);
        true
    }

    /// Drop the binding of this Pen node (it left the mesh).
    pub fn forget_node(&self, node: &str) -> bool {
        let mut c = self.lock();
        let before = c.bindings.len();
        c.bindings.retain(|b| b.pen_node_id != node);
        let changed = c.bindings.len() != before;
        if changed {
            self.save(&c);
        }
        changed
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, MeshCache> {
        self.cache.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn save(&self, cache: &MeshCache) {
        let Some(path) = &self.path else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let bytes = serde_json::to_vec_pretty(cache).map_err(std::io::Error::other)?;
            let tmp = path.with_extension("json.tmp");
            std::fs::write(&tmp, bytes)?;
            std::fs::rename(&tmp, path)
        };
        if let Err(e) = write() {
            tracing::warn!(%e, "the mesh cache could not be written");
        }
    }
}

fn empty() -> MeshCache {
    serde_json::from_value(serde_json::json!({"machines": []})).expect("an empty mesh cache")
}

/// Identity alerts, in host memory only, keyed by the refused Pen node; each remembers which device id the node
/// claimed (host-side, for trust_machine), why it was refused, and the holder: the machine this host has bound to
/// that device id, from its own list (never from the refused peer).
#[derive(Default)]
pub struct IdentityAlerts {
    by_node: Mutex<BTreeMap<String, Raised>>,
}

#[derive(Debug, Clone)]
struct Raised {
    claimed: String,
    reason: Refusal,
    holder: Option<MachineRef>,
}

impl IdentityAlerts {
    pub fn raise(&self, node: &str, claimed: &str, reason: Refusal, holder: Option<MachineRef>) {
        self.lock().insert(
            node.to_owned(),
            Raised {
                claimed: claimed.to_owned(),
                reason,
                holder,
            },
        );
    }
    pub fn clear(&self, node: &str) -> Option<String> {
        self.lock().remove(node).map(|r| r.claimed)
    }
    pub fn claimed(&self, node: &str) -> Option<String> {
        self.lock().get(node).map(|r| r.claimed.clone())
    }
    /// The alerts, sorted by key (FleetSnapshot.alerts).
    pub fn list(&self) -> Vec<FleetAlert> {
        self.lock()
            .iter()
            .filter_map(|(node, r)| identity_alert(node, &r.reason, r.holder.clone()))
            .collect()
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Raised>> {
        self.by_node.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// The identity alert for a refused node: fixed text for its one reason, the node id, the host-known holder; never
/// anything the peer sent.
pub fn identity_alert(
    node: &str,
    reason: &Refusal,
    holder: Option<MachineRef>,
) -> Option<FleetAlert> {
    let machine: MachineRef =
        serde_json::from_value(serde_json::json!({"nodeId": node, "name": UNKNOWN_MACHINE}))
            .ok()?;
    let detail = match reason {
        Refusal::DeviceHeld { .. } => {
            "Refused: the device id it named is bound to another Pen node"
        }
        Refusal::NodeChanged { .. } => "Refused: this Pen node named a different device id before",
        Refusal::Full => "Refused: this host holds the most machines it can bind",
    };
    Some(FleetAlert {
        kind: FleetAlertKind::Identity,
        tone: FleetAlertTone::Destructive,
        machine,
        key: format!("{node}:identity"),
        label: UNKNOWN_MACHINE.to_owned(),
        detail: detail.to_owned(),
        action: None,
        lines: None,
        holder,
    })
}

/// What trust_machine did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    Done,
    NoAlert,
    Changed,
}

/// What a checked hello leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Link(MachineRef),
    Refused(Refusal),
}

/// Checks a hello from Pen node `node` against the table (binding it when it is new) and records or clears the alert.
pub fn decide(
    bindings: &Bindings,
    alerts: &IdentityAlerts,
    node: &str,
    hello: &PeerHello,
    now: &str,
    holder_name: impl Fn(&str) -> Option<String>,
) -> Decision {
    match bindings.check_and_bind(&hello.machine.node_id, node, now) {
        Ok(()) => {
            alerts.clear(node);
            Decision::Link(hello.machine.clone())
        }
        Err(refusal) => {
            match &refusal {
                Refusal::DeviceHeld { holder } => {
                    tracing::warn!(node, holder = %holder, "mesh hello refused: its device id is bound to another Pen node")
                }
                Refusal::NodeChanged { .. } => {
                    tracing::warn!(
                        node,
                        "mesh hello refused: this Pen node presented another device id before"
                    )
                }
                Refusal::Full => {
                    tracing::warn!(node, "mesh hello refused: the binding table is full")
                }
            }
            // the holder: the machine bound to the claimed device id, named from this host's own member list
            let claimed = &hello.machine.node_id;
            let holder = match &refusal {
                Refusal::DeviceHeld { holder } => holder_name(holder).and_then(|name| {
                    serde_json::from_value(serde_json::json!({"nodeId": claimed, "name": name}))
                        .ok()
                }),
                _ => None,
            };
            alerts.raise(node, claimed, refusal.clone(), holder);
            Decision::Refused(refusal)
        }
    }
}

/// The Pen binary of a channel: on PATH, else `~/.local/bin`.
pub fn pen_binary(channel: PenChannel) -> Option<PathBuf> {
    let name = match channel {
        PenChannel::Release => "goat2-pen",
        PenChannel::Dev => "goat2-dev-pen",
    };
    let on_path = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    });
    on_path.or_else(|| {
        let p = PathBuf::from(std::env::var_os("HOME")?)
            .join(".local/bin")
            .join(name);
        p.is_file().then_some(p)
    })
}

/// One member's card stream over Pen: dial its service goat2, check its hello names the bound device id, subscribe.
pub struct PenCardSource {
    node: PenNode,
    binary: PathBuf,
    target: ServiceTarget,
    device: String,
    alerts: Arc<IdentityAlerts>,
}

impl CardSource for PenCardSource {
    type Conn = WsConn<goat2_mesh::pen::ServiceStream>;

    async fn open(
        &mut self,
        after: Option<(goat2_contracts::Epoch, u64)>,
    ) -> Result<Self::Conn, LinkError> {
        let mut socket = dial(&self.node, &self.binary, &self.target).await?;
        let check = HelloCheck {
            expect_device: Some(self.device.clone()),
        };
        match read_hello(&mut socket, &check).await {
            Ok(_) => start_cards(socket, after).await,
            Err(crate::remote_links::HelloError::Identity) => {
                tracing::warn!(node = %self.target.node_id, "mesh hello refused: the node named another device id");
                self.alerts.raise(
                    &self.target.node_id,
                    &self.device,
                    Refusal::NodeChanged {
                        before: self.device.clone(),
                    },
                    None,
                );
                Err(LinkError::Refused)
            }
            Err(_) => Err(LinkError::Refused),
        }
    }
}

async fn dial(
    node: &PenNode,
    binary: &Path,
    target: &ServiceTarget,
) -> Result<tokio_tungstenite::WebSocketStream<goat2_mesh::pen::ServiceStream>, LinkError> {
    let stream = open_service(node, binary, target, crate::pen_service::SERVICE)
        .await
        .map_err(|_| LinkError::Unreachable)?;
    tokio_tungstenite::client_async_with_config(
        format!("ws://goat2{}", crate::ws::peer::PEER_CARDS_PATH),
        stream,
        Some(crate::remote_links::ws_config()),
    )
    .await
    .map(|(s, _)| s)
    .map_err(|_| LinkError::Refused)
}

/// Every member's link for one Pen service run (dropped with the run: links and tasks stop).
pub struct PenLinks {
    node: PenNode,
    binary: PathBuf,
    self_id: String,
    links: Arc<RemoteLinks>,
    bindings: Arc<Bindings>,
    alerts: Arc<IdentityAlerts>,
    members: Mutex<HashMap<String, Member>>,
}

struct Member {
    info: SnapshotMember,
    task: tokio::task::JoinHandle<()>,
}

impl PenLinks {
    pub fn new(
        node: PenNode,
        binary: PathBuf,
        self_id: String,
        links: Arc<RemoteLinks>,
        bindings: Arc<Bindings>,
        alerts: Arc<IdentityAlerts>,
    ) -> Arc<Self> {
        Arc::new(PenLinks {
            node,
            binary,
            self_id,
            links,
            bindings,
            alerts,
            members: Mutex::new(HashMap::new()),
        })
    }

    /// Follow the mesh's members: a new member gets its link task, one that left loses its link, binding and alert.
    pub fn sync(self: &Arc<Self>, members: &[SnapshotMember]) {
        let mut held = self.members.lock().unwrap_or_else(|p| p.into_inner());
        let now: HashMap<&str, &SnapshotMember> = members
            .iter()
            .filter(|m| m.node_id != self.self_id)
            .map(|m| (m.node_id.as_str(), m))
            .collect();
        let gone: Vec<String> = held
            .keys()
            .filter(|n| !now.contains_key(n.as_str()))
            .cloned()
            .collect();
        for node in gone {
            if let Some(m) = held.remove(&node) {
                m.task.abort();
            }
            if let Some(device) = self.bindings.device_of(&node) {
                self.links.remove(&device);
            }
            self.bindings.forget_node(&node);
            self.alerts.clear(&node);
        }
        for (node, info) in now {
            if !held.contains_key(node) {
                let task = tokio::spawn(member(self.clone(), info.clone()));
                held.insert(
                    node.to_owned(),
                    Member {
                        info: info.clone(),
                        task,
                    },
                );
            }
        }
    }

    /// forget_machine: a bound device id drops its binding and link (its cards go with one scoped reset); only its own
    /// node may bind it again for [FORGET_HOLD], which its next hello does. Never moves a device id to another node.
    /// False when no such device id is bound.
    pub fn forget(self: &Arc<Self>, device: &str) -> bool {
        if !self.bindings.forget_device(device) {
            return false;
        }
        self.links.remove(device);
        self.restart_members();
        true
    }

    /// trust_machine: bind the device id the person saw to the refused node, if that is still what the node claims
    /// and the device id is still bound to another node (else Changed; NoAlert without an alert for the node).
    pub fn trust(self: &Arc<Self>, pen_node: &str, device: &str) -> Trust {
        let Some(claimed) = self.alerts.claimed(pen_node) else {
            return Trust::NoAlert;
        };
        let holder = self.bindings.node_of(device);
        if claimed != device || holder.is_none() || holder.as_deref() == Some(pen_node) {
            return Trust::Changed;
        }
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        self.bindings.rebind(device, pen_node, &now);
        self.alerts.clear(pen_node);
        self.links.remove(device);
        self.restart_members();
        Trust::Done
    }

    fn restart_members(self: &Arc<Self>) {
        let mut held = self.members.lock().unwrap_or_else(|p| p.into_inner());
        for (_, m) in held.iter_mut() {
            m.task.abort();
            m.task = tokio::spawn(member(self.clone(), m.info.clone()));
        }
    }

    /// The member list's name for a Pen node (the holder of an identity alert).
    fn member_name(&self, node: &str) -> Option<String> {
        let held = self.members.lock().unwrap_or_else(|p| p.into_inner());
        held.get(node).map(|m| m.info.name.clone())
    }

    pub fn alerts(&self) -> Vec<FleetAlert> {
        self.alerts.list()
    }
}

impl Drop for PenLinks {
    fn drop(&mut self) {
        let held = self.members.get_mut().unwrap_or_else(|p| p.into_inner());
        for (node, m) in held.drain() {
            m.task.abort();
            if let Some(device) = self.bindings.device_of(&node) {
                self.links.remove(&device);
            }
        }
    }
}

/// One member: learn and check its machine (a probe dial through the gate, unless its binding is known), then link
/// it under the bound device id; a refused member is tried again later and stays refused until forgotten.
async fn member(links: Arc<PenLinks>, info: SnapshotMember) {
    let target = ServiceTarget {
        node_id: info.node_id.clone(),
        noise_pub: info.noise_pub.clone(),
    };
    let mut failures = 0u32;
    loop {
        if let Some(device) = links.bindings.device_of(&info.node_id) {
            let machine: Option<MachineRef> =
                serde_json::from_value(serde_json::json!({"nodeId": device, "name": info.name}))
                    .ok();
            let Some(machine) = machine else { return };
            let source = PenCardSource {
                node: links.node.clone(),
                binary: links.binary.clone(),
                target: target.clone(),
                device,
                alerts: links.alerts.clone(),
            };
            if links.links.add(machine, source, DialRank::Direct).is_err() {
                tracing::warn!(node = %info.node_id, "a second link under one device id refused");
            }
            return;
        }
        let probe = async {
            let _slot = links.links.gate().admit(DialRank::Direct).await;
            let mut socket = dial(&links.node, &links.binary, &target).await.ok()?;
            read_hello(&mut socket, &HelloCheck::default()).await.ok()
        };
        match probe.await {
            Some(hello) => {
                let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                let names = |node: &str| links.member_name(node);
                match decide(
                    &links.bindings,
                    &links.alerts,
                    &info.node_id,
                    &hello,
                    &now,
                    names,
                ) {
                    Decision::Link(_) => continue,
                    Decision::Refused(_) => tokio::time::sleep(REFUSED_RETRY).await,
                }
            }
            None => {
                failures = failures.saturating_add(1);
                let wait = goat2_mesh::connect::retry_delay(
                    f64::from(failures - 1),
                    rand::random(),
                    false,
                );
                tokio::time::sleep(wait).await;
            }
        }
    }
}

#[cfg(test)]
#[path = "pen_links_tests.rs"]
mod tests;
