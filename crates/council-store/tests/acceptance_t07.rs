//! T07 — قائمة الجلسات، وسجل قديم يجب أن يبقى مقروءًا. ملف محمي.
use council_core::*;
use council_store::*;

#[test]
fn sessions_are_listed_in_creation_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(&dir.path().join("c.db")).unwrap();
    assert_eq!(store.sessions(), Ok(vec![]));
    for id in ["b", "a", "c"] {
        store.create(id, &[]).unwrap();
    }
    assert_eq!(store.sessions().unwrap(), ["b", "a", "c"]);
}

/// سجل مكتوب بصيغة الإصدار 1. إن كسره تغيير في القواعد أو الأنواع، فارفع SCHEMA_VERSION
/// واكتب ترحيلًا، ولا تعدّل هذا السجل.
const V1_LOG: &[&str] = &[
    r#"{"Said":{"text":"q"}}"#,
    r#"{"SectionEdited":{"section":"a","body":"one","by":{"Member":"advisor"}}}"#,
    r#"{"IssueRaised":{"by":{"Member":"critic"},"target":{"Section":"a"},"severity":"Major","text":"why"}}"#,
    r#"{"SectionEdited":{"section":"a","body":"two","by":{"Member":"advisor"}}}"#,
    r#"{"Ruled":{"issue":1,"ruling":{"by":{"Member":"ruler"},"section":"a","revision":2,"outcome":"Resolved"}}}"#,
    r#"{"Reviewed":{"section":"a","revision":2,"by":{"Member":"ruler"}}}"#,
    r#"{"IssueRaised":{"by":"Owner","target":"Document","severity":"Minor","text":"note"}}"#,
    r#"{"Dismissed":{"issue":2}}"#,
    r#"{"Approved":{"seen":6}}"#,
];

#[test]
fn a_version_1_log_still_replays_the_same_way() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.db");
    let mut store = Store::open(&path).unwrap();
    store.create("s", &[SectionId("a".into())]).unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    for body in V1_LOG {
        raw.execute(
            "INSERT INTO events (session_id, body) VALUES ('s', ?1)",
            [body],
        )
        .unwrap();
    }
    let s = store.load("s").unwrap();
    assert_eq!(s.revision(), 6);
    assert_eq!(s.approval(), Some(&Approval::Clean));
    assert_eq!(
        s.issues()[&1].state,
        IssueState::Resolved {
            section: SectionId("a".into()),
            revision: 2
        }
    );
    assert_eq!(s.issues()[&2].state, IssueState::DismissedByOwner);
    assert_eq!(s.disputes(), [2]);
}
