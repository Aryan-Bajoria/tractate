//! Version history rules, the durable run queue, and the live event stream.

mod common;

use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use common::Server;
use futures::StreamExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use tractate::models::RunStatus;
use tractate::store::Commit;

const THESIS: &str = "Short sentences are easier to read than long ones.";

fn with_line(tex: &str, line: &str) -> String {
    tex.replace(r"\end{document}", &format!("{line}\n\\end{{document}}"))
}

#[tokio::test]
async fn quick_successive_saves_by_one_person_are_one_version() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("writer@example.org").await;
    let user = server.as_user(&cookie);
    let paper = user.new_paper(THESIS).await;
    let url = format!("/api/papers/{paper}/versions");
    let template = user.get(&format!("/api/papers/{paper}")).await.ok()["head"]["tex"].as_str().unwrap().to_owned();

    let first = user.post(&url, json!({ "base_seq": 1, "tex": with_line(&template, "First thought.") })).await.ok();
    let second = user.post(&url, json!({ "base_seq": 2, "tex": with_line(&template, "Second thought.") })).await.ok();
    assert_eq!(
        (first["seq"].as_i64(), second["seq"].as_i64()),
        (Some(2), Some(2)),
        "typing does not flood the history"
    );
    assert_eq!(second["created_at"], first["created_at"], "the amend window does not slide");
    assert!(
        second["tex"].as_str().unwrap().contains("Second thought.")
            && !second["tex"].as_str().unwrap().contains("First thought.")
    );

    // Spans are measured against the version before the edit, so only the new words are the person's.
    let human = second["author"].as_i64();
    let owned: u64 = second["spans"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s[0].as_i64() == human)
        .map(|s| s[1].as_u64().unwrap())
        .sum();
    assert!((1..40).contains(&owned), "{owned} UTF-16 units attributed to the person");

    let unchanged = user.post(&url, json!({ "base_seq": 2, "tex": second["tex"] })).await.ok();
    assert_eq!(unchanged["seq"], 2);

    // Once the window has passed, the next save is a new version.
    sqlx::query("UPDATE versions SET created_at = ? WHERE seq = 2")
        .bind(tractate::db::days_ago(1))
        .execute(&server.app.store.db)
        .await
        .unwrap();
    let later = user
        .post(
            &url,
            json!({ "base_seq": 2, "tex": with_line(&template, "A later thought."), "message": "Add a thought" }),
        )
        .await
        .ok();
    assert_eq!((later["seq"].as_i64(), later["message"].as_str()), (Some(3), Some("Add a thought")));

    let too_big = user.post(&url, json!({ "base_seq": 3, "tex": "x".repeat((2 << 20) + 1) })).await;
    assert_eq!(too_big.status, axum::http::StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_run_is_claimed_once_and_recovered_if_its_worker_dies() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("queue@example.org").await;
    let user = server.as_user(&cookie);
    let models = user.demo_models().await;
    let paper = user.new_paper(THESIS).await;
    let request =
        json!({ "kind": "write", "models": models, "depth": "quick", "target_words": 600, "research": false });
    let run = user.post(&format!("/api/papers/{paper}/runs"), request.clone()).await.ok();
    let store = &server.app.store;

    let claims =
        futures::future::join_all((0..8).map(|i| store.claim(if i % 2 == 0 { "worker-a" } else { "worker-b" }))).await;
    let claimed: Vec<_> = claims.into_iter().filter_map(|c| c.unwrap()).collect();
    assert_eq!(claimed.len(), 1, "several workers can share one queue without running a job twice");
    assert_eq!((claimed[0].id.as_str(), claimed[0].status.as_str()), (run["id"].as_str().unwrap(), "running"));

    assert_eq!(store.reap_stale(chrono::Duration::seconds(90)).await.unwrap(), 0, "a live run is left alone");
    assert!(!store.heartbeat(&claimed[0].id).await.unwrap());
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(store.reap_stale(chrono::Duration::milliseconds(10)).await.unwrap(), 1);

    let reaped = user.get(&format!("/api/papers/{paper}/runs")).await.ok()[0].clone();
    assert_eq!(reaped["status"], "failed");
    assert!(reaped["error"].as_str().unwrap().contains("Start it again"));
    let detail = user.get(&format!("/api/papers/{paper}")).await.ok();
    assert!(detail["active_run"].is_null());
    assert_eq!(detail["paper"]["status"], "failed", "the paper shows that its run did not finish");

    // The paper is free again, and a cancelled queued run never starts.
    let again = user.post(&format!("/api/papers/{paper}/runs"), request).await.ok();
    let cancelled = user.post(&format!("/api/runs/{}/cancel", again["id"].as_str().unwrap()), json!({})).await.ok();
    assert_eq!(cancelled["status"], "cancelled");
    assert!(store.claim("worker-a").await.unwrap().is_none());
    assert_eq!(RunStatus::parse("cancelled"), Some(RunStatus::Cancelled));
}

#[tokio::test]
async fn the_queue_is_shared_fairly_and_capped_for_each_person() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let store = &server.app.store;
    let (busy, quiet) = (server.register("busy@example.org").await, server.register("quiet@example.org").await);
    let (busy, quiet) = (server.as_user(&busy), server.as_user(&quiet));
    let queue = async |user: &common::User<'_>, models: &[String]| {
        let request =
            json!({ "kind": "write", "models": models, "depth": "quick", "target_words": 600, "research": false });
        let paper = user.new_paper(THESIS).await;
        user.post(&format!("/api/papers/{paper}/runs"), request).await
    };
    let id = |reply: &common::Reply| reply.ok()["id"].as_str().unwrap().to_owned();

    let models = busy.demo_models().await;
    let mine = [id(&queue(&busy, &models).await), id(&queue(&busy, &models).await), id(&queue(&busy, &models).await)];
    let refused = queue(&busy, &models).await;
    assert_eq!((refused.status.as_u16(), refused.error_code().as_str()), (429, "rate_limited"));
    let theirs = id(&queue(&quiet, &quiet.demo_models().await).await);

    let mut order = Vec::new();
    while let Some(run) = store.claim("worker").await.unwrap() {
        order.push(run.id);
    }
    let expected = [&mine[0], &theirs, &mine[1], &mine[2]];
    assert!(order.iter().eq(expected), "someone who queued later is not kept waiting behind another's backlog");

    // A run that was given up for dead is told to stop, and a cancelled one is settled exactly once.
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert_eq!(store.reap_stale(chrono::Duration::milliseconds(10)).await.unwrap(), 4);
    assert!(store.heartbeat(&theirs).await.unwrap(), "a run that has ended must not carry on");
    let cancelled = quiet.post(&format!("/api/runs/{theirs}/cancel"), json!({})).await.ok();
    assert_eq!(cancelled["status"], "failed", "cancelling a run that has ended changes nothing");
}

#[tokio::test]
async fn histories_and_save_notes_are_bounded() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("prolific@example.org").await;
    let user = server.as_user(&cookie);
    let paper = user.new_paper(THESIS).await;
    let url = format!("/api/papers/{paper}/versions");
    let template = user.get(&format!("{url}/1")).await.ok()["tex"].as_str().unwrap().to_owned();
    let edited = with_line(&template, "One more line.");

    let wordy = user.post(&url, json!({ "base_seq": 1, "tex": edited, "message": "x".repeat(201) })).await;
    assert_eq!(wordy.status.as_u16(), 400);

    // Pretend the paper already holds as many versions as it may.
    let full = tractate::store::MAX_VERSIONS;
    for sql in ["UPDATE versions SET seq = ?1 WHERE paper_id = ?2", "UPDATE papers SET head_seq = ?1 WHERE id = ?2"] {
        sqlx::query(sql).bind(full).bind(&paper).execute(&server.app.store.db).await.unwrap();
    }
    let save = user.post(&url, json!({ "base_seq": full, "tex": edited })).await;
    let restore = user.post(&format!("/api/papers/{paper}/restore"), json!({ "seq": full })).await;
    let models = user.demo_models().await;
    let run = json!({ "kind": "write", "models": models, "depth": "quick", "target_words": 600, "research": false });
    let run = user.post(&format!("/api/papers/{paper}/runs"), run).await;
    for refused in [save, restore, run] {
        assert_eq!((refused.status.as_u16(), refused.error_code().as_str()), (422, "unprocessable"));
        assert!(refused.json()["error"]["message"].as_str().unwrap().contains("limit of 2000 versions"));
    }
    // A run that was already under way stops here too.
    let store = &server.app.store;
    let commit =
        Commit { author: store.human_author(&paper).await.unwrap(), kind: "agent", message: "m", run_id: None };
    let by_a_run = store.commit(&paper, commit, &edited, "").await.unwrap_err();
    assert!(by_a_run.to_string().contains("limit of 2000 versions"), "{by_a_run}");
}

#[tokio::test]
async fn open_event_streams_are_limited_for_each_person() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("tabs@example.org").await;
    let paper = server.as_user(&cookie).new_paper(THESIS).await;
    let open = || {
        let request = Request::get(format!("/api/papers/{paper}/events")).header("cookie", &cookie);
        tractate::api::router(server.app.clone()).oneshot(request.body(Body::empty()).unwrap())
    };
    let mut held = Vec::new();
    for _ in 0..12 {
        let stream = open().await.unwrap();
        assert_eq!(stream.status().as_u16(), 200);
        held.push(stream);
    }
    assert_eq!(open().await.unwrap().status().as_u16(), 429);
    held.pop();
    assert_eq!(open().await.unwrap().status().as_u16(), 200, "closing a stream frees its place");
}

async fn next_events(
    stream: &mut (impl futures::Stream<Item = Result<axum::body::Bytes, axum::Error>> + Unpin),
    n: usize,
) -> Vec<Value> {
    let mut text = String::new();
    let read = async {
        while text.matches("\n\n").count() < n {
            text.push_str(std::str::from_utf8(&stream.next().await.unwrap().unwrap()).unwrap());
        }
    };
    tokio::time::timeout(Duration::from_secs(10), read).await.expect("events arrive promptly");
    text.split("\n\n")
        .filter_map(|block| block.lines().find_map(|line| line.strip_prefix("data: ")))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect()
}

#[tokio::test]
async fn the_event_stream_replays_then_follows_and_resumes() {
    let server = Server::start(&[("WORKER", "false")]).await;
    let cookie = server.register("watcher@example.org").await;
    let user = server.as_user(&cookie);
    let models = user.demo_models().await;
    let paper = user.new_paper(THESIS).await;
    let request =
        json!({ "kind": "write", "models": models, "depth": "quick", "target_words": 600, "research": false });
    let run = user.post(&format!("/api/papers/{paper}/runs"), request).await.ok();
    let run_id = run["id"].as_str().unwrap();
    let store = &server.app.store;
    let emit = |kind: &'static str| store.emit(&paper, run_id, kind, None, json!({ "n": kind }));
    let first = emit("one").await.unwrap();
    emit("two").await.unwrap();

    let open = |resume: Option<String>| {
        let mut request = Request::get(format!("/api/papers/{paper}/events")).header("cookie", &cookie);
        if let Some(id) = resume {
            request = request.header("last-event-id", id);
        }
        tractate::api::router(server.app.clone()).oneshot(request.body(Body::empty()).unwrap())
    };

    let response = open(None).await.unwrap();
    assert_eq!(response.headers()["content-type"], "text/event-stream");
    let mut stream = response.into_body().into_data_stream();
    let replayed = next_events(&mut stream, 2).await;
    assert_eq!(replayed.iter().map(|e| e["kind"].as_str().unwrap()).collect::<Vec<_>>(), ["one", "two"]);

    emit("three").await.unwrap();
    let live = next_events(&mut stream, 1).await;
    assert_eq!((live[0]["kind"].as_str(), live[0]["run_id"].as_str()), (Some("three"), Some(run_id)));

    // A reconnecting browser sends the last id it saw and misses nothing.
    let mut resumed = open(Some(first.to_string())).await.unwrap().into_body().into_data_stream();
    let rest = next_events(&mut resumed, 2).await;
    assert_eq!(rest.iter().map(|e| e["kind"].as_str().unwrap()).collect::<Vec<_>>(), ["two", "three"]);
}
