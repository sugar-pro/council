//! T06 — خطوة تُثبَّت مرة واحدة وكاملة. ملف محمي.
use council_core::*;
use council_store::*;

fn said(t: &str) -> Event {
    Event::Said { text: t.into() }
}
fn edit() -> Event {
    let by = Actor::Member(MemberId("m".into()));
    Event::SectionEdited {
        section: SectionId("a".into()),
        body: "x".into(),
        by,
    }
}

#[test]
fn a_step_commits_once_and_all_or_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.db");
    let mut store = Store::open(&path).unwrap();
    store.create("s", &[]).unwrap();
    let bad = Event::Dismissed { issue: 99 };
    assert!(store.commit_step("s", "one", &[edit(), bad]).is_err());
    assert!(store.events("s").unwrap().is_empty());
    assert!(!store.step_done("s", "one").unwrap());

    assert_eq!(
        store.commit_step("s", "one", &[said("q"), edit()]),
        Ok(true)
    );
    assert_eq!(store.commit_step("s", "one", &[said("again")]), Ok(false));
    assert_eq!(store.commit_step("s", "empty", &[]), Ok(true));
    drop(store);
    let store = Store::open(&path).unwrap();
    assert!(store.step_done("s", "one").unwrap() && store.step_done("s", "empty").unwrap());
    assert_eq!(store.events("s").unwrap().len(), 2);
    assert_eq!(
        store.load("s").unwrap().revision(),
        1,
        "talk does not change the document"
    );
    assert_eq!(store.step_done("no", "x"), Err(StoreError::NotFound));
    let raw = rusqlite::Connection::open(&path).unwrap();
    assert!(raw.execute("DELETE FROM steps", []).is_err());
}

#[test]
fn a_database_from_a_newer_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.db");
    drop(Store::open(&path).unwrap());
    let raw = rusqlite::Connection::open(&path).unwrap();
    let v: i64 = raw
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, 1);
    raw.execute_batch("PRAGMA user_version = 2;").unwrap();
    drop(raw);
    assert!(Store::open(&path).is_err());
}
