//! T04 — التخزين والاستعادة. ملف محمي.
use council_core::*;
use council_llm::{MicroUsd, Response};
use council_store::*;
use std::path::PathBuf;

fn sec(n: &str) -> SectionId {
    SectionId(n.into())
}
fn who(n: &str) -> Actor {
    Actor::Member(MemberId(n.into()))
}
fn edit(body: &str) -> Event {
    Event::SectionEdited {
        section: sec("a"),
        body: body.into(),
        by: who("advisor"),
    }
}
fn issue() -> Event {
    Event::IssueRaised {
        by: who("critic"),
        target: Target::Section(sec("a")),
        severity: Severity::Major,
        text: "why".into(),
    }
}
fn rule_by(member: &str) -> Event {
    Event::Ruled {
        issue: 1,
        ruling: Ruling {
            by: who(member),
            section: sec("a"),
            revision: 1,
            outcome: Outcome::Resolved,
        },
    }
}
fn setup() -> (tempfile::TempDir, PathBuf, Store) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("council.db");
    let mut store = Store::open(&path).unwrap();
    store.create("s1", &[sec("a")]).unwrap();
    (dir, path, store)
}
fn call(key: &str) -> CallRecord {
    CallRecord {
        request_key: key.into(),
        response: Response {
            text: "r".into(),
            tokens_in: 1,
            tokens_out: 2,
        },
        cost: MicroUsd(500),
    }
}

#[test]
fn reopening_restores_the_same_session() {
    let (_d, path, mut store) = setup();
    let review = Event::Reviewed {
        section: sec("a"),
        revision: 1,
        by: who("critic"),
    };
    for e in [edit("v1"), issue(), rule_by("ruler"), review] {
        store.append("s1", &e).unwrap();
    }
    let seen = store.load("s1").unwrap().revision();
    let last = store.append("s1", &Event::Approved { seen }).unwrap();
    assert_eq!(last.approval(), Some(&Approval::Clean));
    drop(store);
    let store = Store::open(&path).unwrap();
    assert_eq!(
        format!("{:?}", store.load("s1").unwrap()),
        format!("{last:?}")
    );
    assert_eq!(store.events("s1").unwrap().len(), 5);
}

#[test]
fn a_rejected_event_is_never_stored() {
    let (_d, _p, mut store) = setup();
    store.append("s1", &edit("v1")).unwrap();
    store.append("s1", &issue()).unwrap();
    let err = store.append("s1", &rule_by("advisor")).unwrap_err();
    assert_eq!(err, StoreError::Rule(RuleError::SelfRuling));
    assert_eq!(store.events("s1").unwrap().len(), 2);
}

#[test]
fn sessions_are_separate_and_unknown_ones_are_errors() {
    let (_d, _p, mut store) = setup();
    assert_eq!(store.create("s1", &[]), Err(StoreError::Exists));
    store.create("s2", &[]).unwrap();
    store.append("s1", &edit("v1")).unwrap();
    assert!(store.load("s2").unwrap().sections().is_empty());
    assert_eq!(store.load("no").unwrap_err(), StoreError::NotFound);
    assert_eq!(
        store.append("no", &edit("v")).unwrap_err(),
        StoreError::NotFound
    );
    assert_eq!(
        store.record_call("no", "x", &call("k")),
        Err(StoreError::NotFound)
    );
}

#[test]
fn a_second_handle_validates_against_the_latest_state() {
    let (_d, path, mut a) = setup();
    let mut b = Store::open(&path).unwrap();
    a.append("s1", &edit("v1")).unwrap();
    b.load("s1").unwrap();
    a.append("s1", &edit("v2")).unwrap();
    let old = Event::Reviewed {
        section: sec("a"),
        revision: 1,
        by: who("critic"),
    };
    assert_eq!(
        b.append("s1", &old).unwrap_err(),
        StoreError::Rule(RuleError::StaleRevision)
    );
}

#[test]
fn concurrent_writers_lose_nothing() {
    let (_d, path, mut store) = setup();
    store.append("s1", &edit("v1")).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                let mut s = Store::open(&path).unwrap();
                for _ in 0..10 {
                    s.append("s1", &issue()).unwrap();
                }
            });
        }
    });
    let ids: Vec<_> = store.load("s1").unwrap().issues().keys().copied().collect();
    assert_eq!(ids, (1..=60).collect::<Vec<_>>());
}

#[test]
fn a_paid_step_is_recorded_once() {
    let (_d, path, mut store) = setup();
    assert_eq!(store.call("s1", "propose.1").unwrap(), None);
    store.record_call("s1", "propose.1", &call("k")).unwrap();
    store.record_call("s1", "propose.1", &call("k")).unwrap();
    let clash = store.record_call("s1", "propose.1", &call("other"));
    assert_eq!(clash, Err(StoreError::StepConflict));
    // الطلب نفسه في خطوة أخرى استدعاء مستقل.
    store.record_call("s1", "propose.2", &call("k")).unwrap();
    drop(store);
    let store = Store::open(&path).unwrap();
    assert_eq!(store.call("s1", "propose.1").unwrap(), Some(call("k")));
    assert_eq!(store.spent("s1").unwrap(), MicroUsd(1000));
}

#[test]
fn history_cannot_be_rewritten() {
    let (_d, path, mut store) = setup();
    store.append("s1", &edit("v1")).unwrap();
    store.record_call("s1", "p", &call("k")).unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    for sql in [
        "UPDATE events SET body = '{}'",
        "DELETE FROM events",
        "UPDATE calls SET cost = 0",
        "DELETE FROM calls",
    ] {
        assert!(raw.execute(sql, []).is_err(), "{sql}");
    }
}
