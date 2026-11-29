//! One remote machine's cards as this host holds them (R-D; owner option B 2026-11-30; PRD perf.md #14 inv. 2-3).
//! The host numbers the machine's cards itself: `seq` rises across the machine's own epoch changes, and
//! `generation` names this projection, so a client cursor `{generation, seq}` stays valid until the projection
//! starts over (contract `RemoteCardCursor`). Every operation touches only the cards it changes (maps keyed by
//! thread and ordered by seq): a catch-up is one range read, never a scan of the machine's cards. A remote store
//! that changes epoch replays its cards; the projection diffs that replay against what it held and reports only
//! the differences, so clients see card changes and removals, never a reset.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use goat2_contracts::{Epoch, MachineRef, ThreadCard, ThreadId};
use rand::RngCore as _;

/// Removal records kept for catch-up; a cursor older than the oldest one dropped is unservable.
pub const MAX_REMOVALS: usize = 4096;

/// A change to forward to clients, numbered in this projection.
#[derive(Debug, Clone, PartialEq)]
pub enum CardChange {
    /// The current card; its `card_seq` is this projection's seq and `machine` is set.
    Changed(Arc<ThreadCard>),
    Removed {
        thread_id: ThreadId,
        card_seq: u64,
    },
}

/// A client cursor this projection cannot serve: another generation, ahead of it, or older than its removals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unservable;

struct Held {
    card: Arc<ThreadCard>,
    remote_seq: u64,
    activity: Activity,
}

pub struct MachineCards {
    machine: MachineRef,
    generation: Epoch,
    last_seq: u64,
    cap: usize,
    /// The machine's own store epoch and the newest seq of it applied: where to resubscribe from.
    remote: Option<(Epoch, u64)>,
    held: HashMap<ThreadId, Held>,
    /// seq -> (thread, held): held cards (true) and removals (false).
    by_seq: BTreeMap<u64, (ThreadId, bool)>,
    seq_of: HashMap<ThreadId, u64>,
    /// Seqs of the removals in `by_seq`, oldest first.
    gone: BTreeSet<u64>,
    /// Catch-up from a seq below this is unservable.
    floor: u64,
    by_activity: BTreeSet<(Activity, ThreadId)>,
    /// Threads the machine has that this projection leaves out (over the cap).
    omitted: BTreeSet<ThreadId>,
    /// A replay after the machine's store changed epoch, collected until it is caught up.
    staging: Option<HashMap<ThreadId, ThreadCard>>,
    /// A held card was removed while others were left out: a replay would refill the projection.
    refill: bool,
}

fn new_generation() -> Epoch {
    let mut b = [0u8; 16];
    rand::rng().fill_bytes(&mut b);
    Epoch::new(b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

/// When the card last moved, as an instant (RFC 3339 strings with other offsets or precision don't sort as
/// text; review of bac49cdf4da, P2 3). An unreadable time counts as the oldest.
type Activity = (i64, u32);

fn activity(card: &ThreadCard) -> Activity {
    let text = card.last_activity_at.as_deref().unwrap_or(&card.updated_at);
    chrono::DateTime::parse_from_rfc3339(text)
        .map(|t| (t.timestamp(), t.timestamp_subsec_nanos()))
        .unwrap_or((i64::MIN, 0))
}

/// Equal apart from the numbering the projection sets.
fn same(a: &ThreadCard, b: &ThreadCard) -> bool {
    let mut b = b.clone();
    b.card_seq = a.card_seq;
    b.machine = a.machine.clone();
    *a == b
}

impl MachineCards {
    /// An empty projection of `machine` holding at most `cap` cards (the least recently active go first).
    pub fn new(machine: MachineRef, cap: usize) -> Self {
        MachineCards {
            machine,
            generation: new_generation(),
            last_seq: 0,
            cap: cap.max(1),
            remote: None,
            held: HashMap::new(),
            by_seq: BTreeMap::new(),
            seq_of: HashMap::new(),
            gone: BTreeSet::new(),
            floor: 0,
            by_activity: BTreeSet::new(),
            omitted: BTreeSet::new(),
            staging: None,
            refill: false,
        }
    }

    pub fn generation(&self) -> &Epoch {
        &self.generation
    }

    /// The newest seq of this projection (the client cursor after a full catch-up).
    pub fn seq(&self) -> u64 {
        self.last_seq
    }

    /// Where to resubscribe to the machine from: its store epoch and the newest of its seqs applied.
    /// `None`: resubscribe without a cursor and call [Self::begin_replay] first (nothing applied yet, an
    /// interrupted replay, or a refill wanted).
    pub fn resume_from(&self) -> Option<(Epoch, u64)> {
        if self.refill {
            return None;
        }
        self.remote.clone()
    }

    /// Cards of the machine this projection leaves out.
    pub fn omitted(&self) -> u64 {
        self.omitted.len() as u64
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// The machine sent `cards_reset`: its cards follow and are compared at `caught_up`.
    pub fn reset(&mut self, _epoch: Epoch) {
        self.begin_replay();
    }

    /// The host resubscribes to the machine from the start: its cards are staged and compared at `caught_up`.
    pub fn begin_replay(&mut self) {
        self.staging = Some(HashMap::new());
        self.remote = None;
    }

    /// The link to the machine ended. A replay cut short is dropped, never committed: the next link replays
    /// in full (review of bac49cdf4da, P1).
    pub fn disconnected(&mut self) {
        if self.staging.take().is_some() {
            self.remote = None;
        }
    }

    /// The machine sent a card (in its seq order).
    pub fn changed(&mut self, card: ThreadCard) -> Vec<CardChange> {
        if let Some(staged) = self.staging.as_mut() {
            staged.insert(card.id.clone(), card);
            return Vec::new();
        }
        self.note_remote(card.card_seq);
        // the machine's own order: an older or repeated card of a thread changes nothing
        if self
            .held
            .get(&card.id)
            .is_some_and(|h| h.remote_seq >= card.card_seq)
        {
            return Vec::new();
        }
        self.apply(card)
    }

    /// The machine removed a thread (in its seq order).
    pub fn removed(&mut self, thread_id: ThreadId, remote_seq: u64) -> Vec<CardChange> {
        if let Some(staged) = self.staging.as_mut() {
            staged.remove(&thread_id);
            return Vec::new();
        }
        self.note_remote(remote_seq);
        self.omitted.remove(&thread_id);
        match self.held.get(&thread_id) {
            Some(h) if h.remote_seq < remote_seq => {
                // a place is free while cards are left out: only a replay can bring them back (the projection
                // keeps no omitted card; review of bac49cdf4da, P2 2)
                if !self.omitted.is_empty() {
                    self.refill = true;
                }
                self.remove(&thread_id).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// The machine sent `cards_caught_up` with its cursor. After a replay this reports the differences.
    pub fn caught_up(&mut self, epoch: Epoch, remote_seq: u64) -> Vec<CardChange> {
        let mut out = Vec::new();
        if let Some(staged) = self.staging.take() {
            self.refill = false;
            let gone: Vec<ThreadId> = self
                .held
                .keys()
                .filter(|id| !staged.contains_key(*id))
                .cloned()
                .collect();
            for id in gone {
                out.extend(self.remove(&id));
            }
            self.omitted.retain(|id| staged.contains_key(id));
            // in the machine's new order, so the projection's seqs follow it
            let mut cards: Vec<ThreadCard> = staged.into_values().collect();
            cards.sort_by_key(|c| c.card_seq);
            for card in cards {
                match self.held.get_mut(&card.id) {
                    Some(h) if same(&h.card, &card) => h.remote_seq = card.card_seq,
                    _ => out.extend(self.apply(card)),
                }
            }
        }
        self.remote = Some((epoch, remote_seq));
        out
    }

    /// Everything after `after` in this projection's order: current cards and removals.
    pub fn catch_up(&self, generation: &Epoch, after: u64) -> Result<Vec<CardChange>, Unservable> {
        if *generation != self.generation || after > self.last_seq || after < self.floor {
            return Err(Unservable);
        }
        Ok(self
            .by_seq
            .range(after + 1..)
            .map(|(seq, (id, live))| match (live, self.held.get(id)) {
                (true, Some(h)) => CardChange::Changed(h.card.clone()),
                _ => CardChange::Removed {
                    thread_id: id.clone(),
                    card_seq: *seq,
                },
            })
            .collect())
    }

    /// Every held card in seq order (a client starting from nothing).
    pub fn cards(&self) -> Vec<Arc<ThreadCard>> {
        self.by_seq
            .values()
            .filter_map(|(id, live)| live.then(|| self.held.get(id)).flatten())
            .map(|h| h.card.clone())
            .collect()
    }

    fn note_remote(&mut self, remote_seq: u64) {
        if let Some((_, seq)) = self.remote.as_mut() {
            *seq = (*seq).max(remote_seq);
        }
    }

    fn next(&mut self) -> u64 {
        self.last_seq += 1;
        self.last_seq
    }

    fn apply(&mut self, mut card: ThreadCard) -> Vec<CardChange> {
        let remote_seq = card.card_seq;
        let mut out = Vec::new();
        let id = card.id.clone();
        if !self.held.contains_key(&id) && self.held.len() >= self.cap {
            // over the cap: the least recently active card makes room, unless this one is older still
            let act = activity(&card);
            match self.by_activity.iter().next().cloned() {
                Some((oldest, oldest_id)) if oldest < act => {
                    out.extend(self.remove(&oldest_id));
                    self.omitted.insert(oldest_id);
                }
                _ => {
                    self.omitted.insert(id);
                    return out;
                }
            }
        }
        self.omitted.remove(&id);
        let seq = self.next();
        card.card_seq = seq;
        card.machine = Some(self.machine.clone());
        let act = activity(&card);
        if let Some(old) = self.held.remove(&id) {
            self.by_activity.remove(&(old.activity, id.clone()));
        }
        self.unlink(&id);
        self.by_seq.insert(seq, (id.clone(), true));
        self.seq_of.insert(id.clone(), seq);
        self.by_activity.insert((act, id.clone()));
        let card = Arc::new(card);
        self.held.insert(
            id,
            Held {
                card: card.clone(),
                remote_seq,
                activity: act,
            },
        );
        out.push(CardChange::Changed(card));
        out
    }

    fn remove(&mut self, id: &ThreadId) -> Option<CardChange> {
        let old = self.held.remove(id)?;
        self.by_activity.remove(&(old.activity, id.clone()));
        self.unlink(id);
        let seq = self.next();
        self.by_seq.insert(seq, (id.clone(), false));
        self.seq_of.insert(id.clone(), seq);
        self.gone.insert(seq);
        while self.gone.len() > MAX_REMOVALS {
            let Some(s) = self.gone.pop_first() else {
                break;
            };
            if let Some((i, _)) = self.by_seq.remove(&s)
                && self.seq_of.get(&i) == Some(&s)
            {
                self.seq_of.remove(&i);
            }
            self.floor = self.floor.max(s);
        }
        Some(CardChange::Removed {
            thread_id: id.clone(),
            card_seq: seq,
        })
    }

    /// Drops the thread's previous entry in the seq order.
    fn unlink(&mut self, id: &ThreadId) {
        if let Some(s) = self.seq_of.remove(id) {
            self.by_seq.remove(&s);
            self.gone.remove(&s);
        }
    }
}

#[cfg(test)]
#[path = "cards_tests.rs"]
mod tests;
