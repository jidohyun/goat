//! queued_run.start: one queued input of a stopped thread starts now, alone, through the normal
//! start path; the Stop hold stays for the other queued inputs (v1 Orchestrator.ts:12370-12400
//! @916b5ccc1b2). Every refusal comes before any effect.

use super::*;
use goat2_contracts::{InputId, RunId};

async fn stop(t: &T, id: &ThreadId, key: &str) {
    t.host
        .command(ClientFrame::StopThread {
            req_id: format!("r-{key}"),
            client_request_id: key.into(),
            thread_id: id.clone(),
        })
        .await
        .unwrap();
}

async fn queue(t: &T, id: &ThreadId, key: &str) -> InputId {
    send(t, id, key, key, InputMode::Followup)
        .await
        .input_id
        .unwrap()
}

async fn start(t: &T, id: &ThreadId, input: &InputId) -> Result<Option<RunId>, &'static str> {
    t.host
        .start_queued_input(id, input)
        .await
        .map(|s| s.run_id)
        .map_err(|r| r.code.as_str())
}

fn queued(t: &T, id: &ThreadId) -> Vec<InputId> {
    let fold = t.host.store().fold(id).unwrap();
    fold.queued_inputs
        .iter()
        .map(|q| q.input_id.clone())
        .collect()
}

/// Three inputs queued behind a running turn, then Stop: the run ends, the three stay held.
async fn stopped_with_three(t: &T, key: &str) -> (ThreadId, [InputId; 3]) {
    let id = start_user_thread(t, key, Some("first")).await;
    eventually("running", || running(t, &id)).await;
    let a = queue(t, &id, &format!("{key}-a")).await;
    let b = queue(t, &id, &format!("{key}-b")).await;
    let c = queue(t, &id, &format!("{key}-c")).await;
    stop(t, &id, &format!("{key}-stop")).await;
    eventually("stopped", || {
        count(t, &id, "run.finished") == 1 && !running(t, &id)
    })
    .await;
    (id, [a, b, c])
}

#[tokio::test]
async fn a_stopped_thread_starts_the_selected_queued_input_alone_and_stays_held() {
    let t = setup(manual()).await;
    let (id, [a, b, c]) = stopped_with_three(&t, "qs").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(turns(&t, &id).len(), 1, "held: nothing started");
    let run = start(&t, &id, &b)
        .await
        .unwrap()
        .expect("its run.started is written");
    assert!(events(&t, &id).iter().any(
        |e| matches!(e, LogEvent::RunStarted(r) if r.run_id == run && r.input_ids == [b.clone()])
    ));
    eventually("second turn", || turns(&t, &id).len() == 2).await;
    assert_eq!(turns(&t, &id)[1], vec![b.to_string()]);
    assert_eq!(start(&t, &id, &a).await, Err("thread_running"));
    t.fake.finish_turn(&id, "done");
    eventually("finished", || count(&t, &id, "run.finished") == 2).await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(turns(&t, &id).len(), 2, "the hold stays for the rest");
    assert_eq!(queued(&t, &id), [a, c]);
    // Delivered inputs are stale selections.
    assert_eq!(start(&t, &id, &b).await, Err("not_queued"));
    let first = InputId::new(turns(&t, &id)[0][0].clone());
    assert_eq!(start(&t, &id, &first).await, Err("not_queued"));
}

#[tokio::test]
async fn a_queued_start_needs_a_stop_hold_and_a_still_queued_input() {
    let t = setup(manual()).await;
    // Idle without a Stop hold: refused before the input is even looked at.
    let idle = start_user_thread(&t, "qs-idle", Some("first")).await;
    eventually("running", || running(&t, &idle)).await;
    let first = InputId::new(turns(&t, &idle)[0][0].clone());
    t.fake.finish_turn(&idle, "done");
    eventually("idle", || count(&t, &idle, "run.finished") == 1).await;
    assert_eq!(start(&t, &idle, &first).await, Err("thread_running"));
    // Cancelled while stopped.
    let (id, [a, _, _]) = stopped_with_three(&t, "qs-cancel").await;
    t.host
        .command(ClientFrame::CancelQueued {
            req_id: "r".into(),
            client_request_id: "qs-cancel-x".into(),
            thread_id: id.clone(),
            input_id: a.clone(),
        })
        .await
        .unwrap();
    assert_eq!(start(&t, &id, &a).await, Err("not_queued"));
    assert_eq!(turns(&t, &id).len(), 1);
}

#[tokio::test]
async fn a_queued_start_is_refused_behind_a_resend_hold() {
    let t = setup(FakeScript {
        fail_start: Some("no engine".into()),
        ..manual()
    })
    .await;
    let id = start_user_thread(&t, "qs-resend", Some("first")).await;
    eventually("resend request", || {
        let fold = t.host.store().fold(&id).unwrap();
        fold.open_requests
            .iter()
            .any(|r| r.kind == RequestKind::Resend)
    })
    .await;
    let a = queue(&t, &id, "qs-resend-a").await;
    stop(&t, &id, "qs-resend-stop").await;
    assert_eq!(start(&t, &id, &a).await, Err("resend_held"));
}

#[tokio::test]
async fn a_fenced_thread_refuses_a_queued_start_first() {
    let (t, _fail, fail_type) = flaky_setup(manual()).await;
    let id = start_user_thread(&t, "qs-fence", None).await;
    *fail_type.lock().unwrap() = Some("run.started");
    let a = t
        .host
        .command(send_frame(&id, "qs-fence-1", InputMode::Followup))
        .await
        .unwrap()
        .input_id
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    *fail_type.lock().unwrap() = None;
    assert_eq!(start(&t, &id, &a).await, Err("restart_required"));
}
