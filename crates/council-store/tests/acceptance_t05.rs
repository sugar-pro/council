//! T05 — كلفة فاسدة أو خارج المدى تُرفض ولا تتحول رقمًا آخر. ملف محمي.
use council_llm::{MicroUsd, Response};
use council_store::*;

fn answer() -> Response {
    Response {
        text: String::new(),
        tokens_in: 0,
        tokens_out: 0,
    }
}

#[test]
fn negative_stored_cost_is_corrupt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.db");
    let mut store = Store::open(&path).unwrap();
    store.create("s", &[]).unwrap();
    let rec = CallRecord {
        request_key: "k".into(),
        response: answer(),
        cost: MicroUsd(1),
    };
    store.record_call("s", "a", &rec).unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    let json = serde_json::to_string(&answer()).unwrap();
    raw.execute(
        "INSERT INTO calls (session_id, step, request_key, response, cost) VALUES ('s','b','k',?1,-1)",
        [json],
    )
    .unwrap();
    assert!(matches!(store.call("s", "b"), Err(StoreError::Corrupt(_))));
    assert!(matches!(store.spent("s"), Err(StoreError::Corrupt(_))));
}

#[test]
fn a_cost_the_database_cannot_hold_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("c.db")).unwrap();
    store.create("s", &[]).unwrap();
    let rec = CallRecord {
        request_key: "k".into(),
        response: answer(),
        cost: MicroUsd(u64::MAX),
    };
    assert!(store.record_call("s", "a", &rec).is_err());
    assert_eq!(store.call("s", "a").unwrap(), None);
}
