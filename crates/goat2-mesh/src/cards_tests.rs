use super::*;

const CARD: &str = include_str!("../../goat2-contracts/tests/fixtures/thread_card/example.json");

fn card(id: &str, remote_seq: u64, title: &str, at: &str) -> ThreadCard {
    let mut c: ThreadCard = serde_json::from_str(CARD).unwrap();
    c.id = ThreadId::new(id);
    c.card_seq = remote_seq;
    c.title = title.into();
    c.updated_at = at.into();
    c.last_activity_at = None;
    c
}

fn machine() -> MachineRef {
    serde_json::from_value(serde_json::json!({"nodeId":"m1","name":"Mac"})).unwrap()
}

fn ids(changes: &[CardChange]) -> Vec<String> {
    changes
        .iter()
        .map(|c| match c {
            CardChange::Changed(card) => format!("+{}@{}", card.id, card.card_seq),
            CardChange::Removed {
                thread_id,
                card_seq,
            } => format!("-{thread_id}@{card_seq}"),
        })
        .collect()
}

const T: &str = "2026-11-30T00:00:00Z";

fn live(p: &mut MachineCards, cards: &[(&str, u64)]) {
    for (id, seq) in cards {
        p.changed(card(id, *seq, "t", T));
    }
    p.caught_up(
        Epoch::new("remote-1"),
        cards.iter().map(|c| c.1).max().unwrap_or(0),
    );
}

#[test]
fn cards_are_renumbered_tagged_with_their_machine_and_caught_up_by_range() {
    let mut p = MachineCards::new(machine(), cap(100));
    live(&mut p, &[("a", 10), ("b", 11), ("c", 12)]);
    assert_eq!(p.seq(), 3);
    assert!(p.cards().iter().all(|c| c.machine == Some(machine())));
    let g = p.generation().clone();
    // a stale or repeated card of the machine changes nothing
    assert!(p.changed(card("a", 10, "old", T)).is_empty());
    assert_eq!(ids(&p.changed(card("b", 20, "b2", T))), ["+b@4"]);
    assert_eq!(ids(&p.removed(ThreadId::new("a"), 21)), ["-a@5"]);
    assert_eq!(ids(&p.catch_up(&g, 3).unwrap()), ["+b@4", "-a@5"]);
    assert_eq!(ids(&p.catch_up(&g, 0).unwrap()), ["+c@3", "+b@4", "-a@5"]);
    assert!(p.catch_up(&g, 5).unwrap().is_empty());
    assert_eq!(p.resume_from(), Some((Epoch::new("remote-1"), 21)));
}

#[test]
fn a_machine_that_changed_epoch_replays_and_only_the_differences_go_out() {
    let mut p = MachineCards::new(machine(), cap(100));
    live(&mut p, &[("a", 10), ("b", 11), ("c", 12)]);
    let g = p.generation().clone();
    // the machine's store restarted its seqs under a new epoch
    p.reset(Epoch::new("remote-2"));
    assert!(p.changed(card("a", 1, "t", T)).is_empty());
    assert!(p.changed(card("b", 2, "b changed", T)).is_empty());
    assert!(p.changed(card("d", 3, "t", T)).is_empty());
    let out = p.caught_up(Epoch::new("remote-2"), 3);
    assert_eq!(ids(&out), ["-c@4", "+b@5", "+d@6"]);
    // still one generation: a client at seq 3 catches up by range, no reset
    assert_eq!(ids(&p.catch_up(&g, 3).unwrap()), ["-c@4", "+b@5", "+d@6"]);
    assert_eq!(p.resume_from(), Some((Epoch::new("remote-2"), 3)));
    // the new epoch's order holds from now on
    assert!(p.changed(card("a", 1, "t", T)).is_empty());
    assert_eq!(ids(&p.changed(card("a", 4, "a2", T))), ["+a@7"]);
}

#[test]
fn another_generation_a_cursor_ahead_or_one_older_than_the_kept_removals_is_unservable() {
    let mut p = MachineCards::new(machine(), cap(100_000));
    live(&mut p, &[("a", 1)]);
    let g = p.generation().clone();
    assert_eq!(p.catch_up(&Epoch::new("other"), 0), Err(Unservable));
    assert_eq!(p.catch_up(&g, 99), Err(Unservable));
    for i in 0..=MAX_REMOVALS as u64 {
        let id = format!("t{i}");
        p.changed(card(&id, 10 + 2 * i, "t", T));
        p.removed(ThreadId::new(id), 11 + 2 * i);
    }
    assert_eq!(
        p.catch_up(&g, 0),
        Err(Unservable),
        "the oldest removals were dropped"
    );
    let recent = p.seq() - 10;
    assert!(p.catch_up(&g, recent).is_ok());
}

#[test]
fn over_the_cap_the_least_recently_active_card_gives_way_and_is_counted() {
    let mut p = MachineCards::new(machine(), cap(2));
    p.changed(card("old", 1, "t", "2026-11-01T00:00:00Z"));
    p.changed(card("mid", 2, "t", "2026-11-15T00:00:00Z"));
    assert_eq!(
        ids(&p.changed(card("new", 3, "t", "2026-11-30T00:00:00Z"))),
        ["-old@3", "+new@4"]
    );
    assert_eq!((p.len(), p.omitted()), (2, 1));
    // a card older than everything held stays out
    assert!(
        p.changed(card("ancient", 4, "t", "2026-01-01T00:00:00Z"))
            .is_empty()
    );
    assert_eq!(p.omitted(), 2);
    // the machine removing an omitted thread uncounts it
    p.removed(ThreadId::new("ancient"), 5);
    assert_eq!(p.omitted(), 1);
}

#[test]
fn ten_thousand_cards_with_five_percent_churn_catch_up_exactly_the_changed_ones() {
    let mut p = MachineCards::new(machine(), cap(20_000));
    for i in 0..10_000u64 {
        p.changed(card(&format!("t{i:05}"), i + 1, "t", T));
    }
    let (g, cursor) = (p.generation().clone(), p.seq());
    for i in (0..10_000u64).step_by(20) {
        p.changed(card(&format!("t{i:05}"), 20_000 + i, "changed", T));
    }
    let out = p.catch_up(&g, cursor).unwrap();
    assert_eq!(out.len(), 500);
    assert!(
        out.iter()
            .all(|c| matches!(c, CardChange::Changed(card) if card.title == "changed"))
    );
}

#[test]
fn a_replay_cut_short_is_dropped_and_the_next_link_replays_in_full() {
    let mut p = MachineCards::new(machine(), cap(100));
    live(&mut p, &[("a", 10), ("b", 11), ("c", 12)]);
    let g = p.generation().clone();
    // the machine starts a replay, sends one card, and the link drops
    p.reset(Epoch::new("remote-2"));
    p.changed(card("a", 1, "t", T));
    p.disconnected();
    assert_eq!(
        p.resume_from(),
        None,
        "no cursor to resume from: replay in full"
    );
    assert_eq!(p.len(), 3, "nothing committed from the partial replay");
    // the next link replays everything; only real differences go out
    p.begin_replay();
    for (id, seq) in [("a", 1), ("b", 2), ("c", 3)] {
        p.changed(card(id, seq, "t", T));
    }
    assert!(p.caught_up(Epoch::new("remote-2"), 3).is_empty());
    assert_eq!(p.len(), 3);
    assert!(p.catch_up(&g, 3).unwrap().is_empty());
}

#[test]
fn a_freed_place_with_cards_left_out_asks_for_a_replay_that_refills_it() {
    let mut p = MachineCards::new(machine(), cap(2));
    p.changed(card("a", 1, "t", "2026-11-20T00:00:00Z"));
    p.changed(card("b", 2, "t", "2026-11-21T00:00:00Z"));
    p.changed(card("c", 3, "t", "2026-11-01T00:00:00Z")); // older than both: left out
    p.caught_up(Epoch::new("r"), 3);
    assert_eq!(p.omitted(), 1);
    p.removed(ThreadId::new("a"), 4);
    assert_eq!(p.resume_from(), None, "a refill is wanted");
    p.begin_replay();
    p.changed(card("b", 2, "t", "2026-11-21T00:00:00Z"));
    p.changed(card("c", 3, "t", "2026-11-01T00:00:00Z"));
    let out = p.caught_up(Epoch::new("r"), 4);
    assert_eq!(ids(&out).len(), 1);
    assert!(ids(&out)[0].starts_with("+c@"));
    assert_eq!((p.len(), p.omitted()), (2, 0));
    assert_eq!(p.resume_from(), Some((Epoch::new("r"), 4)));
}

#[test]
fn activity_is_compared_as_instants_not_text() {
    let mut p = MachineCards::new(machine(), cap(1));
    // 10:00+09:00 is 01:00Z: older than 02:00Z although it sorts after it as text
    p.changed(card("tokyo", 1, "t", "2026-11-30T10:00:00+09:00"));
    let out = p.changed(card("utc", 2, "t", "2026-11-30T02:00:00Z"));
    assert_eq!(ids(&out), ["-tokyo@2", "+utc@3"]);
}

fn cap(n: usize) -> NonZeroUsize {
    NonZeroUsize::new(n).unwrap()
}

#[test]
fn an_older_or_repeated_event_changes_nothing_for_a_removed_or_left_out_thread() {
    let mut p = MachineCards::new(machine(), cap(1));
    live(&mut p, &[("a", 10)]);
    assert_eq!(ids(&p.removed(ThreadId::new("a"), 11)).len(), 1);
    // a repeated card from before the removal does not bring the thread back
    assert!(p.changed(card("a", 10, "t", T)).is_empty());
    assert_eq!(p.len(), 0);
    // left out: an older removal neither removes nor uncounts it
    p.changed(card("held", 20, "t", "2026-11-30T00:00:00Z"));
    p.changed(card("old", 21, "t", "2026-01-01T00:00:00Z"));
    assert_eq!(p.omitted(), 1);
    assert!(p.removed(ThreadId::new("old"), 19).is_empty());
    assert_eq!(p.omitted(), 1);
}

#[test]
fn a_replay_ending_under_another_epoch_is_dropped_and_replayed_in_full() {
    let mut p = MachineCards::new(machine(), cap(100));
    live(&mut p, &[("a", 10), ("b", 11)]);
    p.reset(Epoch::new("remote-2"));
    p.changed(card("a", 1, "t", T));
    assert!(p.caught_up(Epoch::new("remote-3"), 1).is_empty());
    assert_eq!(p.len(), 2, "nothing committed");
    assert_eq!(p.resume_from(), None, "replay again in full");
}
