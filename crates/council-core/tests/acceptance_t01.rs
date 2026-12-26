//! T01 — قواعد الإغلاق. ملف محمي: لا يعدّله الوكيل المنفّذ.
use council_core::*;

fn sec(n: &str) -> SectionId {
    SectionId(n.into())
}
fn who(n: &str) -> Actor {
    Actor::Member(MemberId(n.into()))
}
fn ruling(by: Actor, s: &str, revision: u32, outcome: Outcome) -> Ruling {
    Ruling {
        by,
        section: sec(s),
        revision,
        outcome,
    }
}
/// قسم "a" كتبه advisor، واعتراض جوهري عليه من critic.
fn setup() -> (Session, IssueId) {
    let mut s = Session::new([sec("a")]);
    s.edit_section(sec("a"), "v1", who("advisor"));
    let i = s
        .raise(
            who("critic"),
            Target::Section(sec("a")),
            Severity::Fatal,
            "wrong",
        )
        .unwrap();
    (s, i)
}

#[test]
fn author_cannot_rule_own_section() {
    let (mut s, i) = setup();
    let r = ruling(who("advisor"), "a", 1, Outcome::Resolved);
    assert_eq!(s.rule(i, r), Err(RuleError::SelfRuling));
    assert_eq!(s.issues()[&i].state, IssueState::Open);
}

#[test]
fn earlier_authors_stay_authors() {
    let (mut s, i) = setup();
    s.edit_section(sec("a"), "v2", who("editor"));
    let r = ruling(who("advisor"), "a", 2, Outcome::Resolved);
    assert_eq!(s.rule(i, r), Err(RuleError::SelfRuling));
}

#[test]
fn independent_ruler_resolves_current_revision_only() {
    let (mut s, i) = setup();
    assert_eq!(s.edit_section(sec("a"), "v2", who("advisor")), 2);
    let stale = ruling(who("ruler"), "a", 1, Outcome::Resolved);
    assert_eq!(s.rule(i, stale), Err(RuleError::StaleRevision));
    s.rule(i, ruling(who("ruler"), "a", 2, Outcome::Resolved))
        .unwrap();
    assert_eq!(
        s.issues()[&i].state,
        IssueState::Resolved {
            section: sec("a"),
            revision: 2
        }
    );
}

#[test]
fn upheld_keeps_issue_open() {
    let (mut s, i) = setup();
    s.rule(i, ruling(who("ruler"), "a", 1, Outcome::Upheld))
        .unwrap();
    assert_eq!(s.issues()[&i].state, IssueState::Open);
}

#[test]
fn only_owner_closes_owner_issue() {
    let (mut s, _) = setup();
    let i = s
        .raise(
            Actor::Owner,
            Target::Section(sec("a")),
            Severity::Major,
            "no",
        )
        .unwrap();
    let r = ruling(who("ruler"), "a", 1, Outcome::Resolved);
    assert_eq!(s.rule(i, r), Err(RuleError::OwnerOnly));
    s.rule(i, ruling(Actor::Owner, "a", 1, Outcome::Resolved))
        .unwrap();
}

#[test]
fn editing_reopens_resolution() {
    let (mut s, i) = setup();
    s.rule(i, ruling(who("ruler"), "a", 1, Outcome::Resolved))
        .unwrap();
    s.edit_section(sec("a"), "v2", who("advisor"));
    assert_eq!(s.issues()[&i].state, IssueState::Open);
}

#[test]
fn identical_text_is_not_a_new_revision() {
    let (mut s, i) = setup();
    s.rule(i, ruling(who("ruler"), "a", 1, Outcome::Resolved))
        .unwrap();
    let doc = s.revision();
    assert_eq!(s.edit_section(sec("a"), "v1", who("other")), 1);
    assert_eq!(s.revision(), doc);
    assert!(matches!(s.issues()[&i].state, IssueState::Resolved { .. }));
    assert!(!s.sections()[&sec("a")]
        .authors
        .contains(&MemberId("other".into())));
}

#[test]
fn missing_item_is_resolved_by_pointing_at_a_section() {
    let (mut s, _) = setup();
    let i = s
        .raise(
            who("critic"),
            Target::Document,
            Severity::Major,
            "no alternative",
        )
        .unwrap();
    s.edit_section(sec("b"), "alternative", who("advisor"));
    s.rule(i, ruling(who("ruler"), "b", 1, Outcome::Resolved))
        .unwrap();
    s.edit_section(sec("b"), "removed it", who("advisor"));
    assert_eq!(s.issues()[&i].state, IssueState::Open);
}

#[test]
fn section_issue_cannot_be_closed_via_another_section() {
    let (mut s, i) = setup();
    s.edit_section(sec("b"), "x", who("advisor"));
    let r = ruling(who("ruler"), "b", 1, Outcome::Resolved);
    assert_eq!(s.rule(i, r), Err(RuleError::WrongSection));
}

#[test]
fn owner_dismissal_survives_edits_and_stays_visible() {
    let (mut s, i) = setup();
    s.owner_dismiss(i).unwrap();
    s.edit_section(sec("a"), "v2", who("advisor"));
    assert_eq!(s.issues()[&i].state, IssueState::DismissedByOwner);
    assert!(s.disputes().contains(&i));
    assert_eq!(s.owner_dismiss(i), Err(RuleError::NotOpen));
}

#[test]
fn unknown_ids_are_errors_not_panics() {
    let (mut s, i) = setup();
    let r = ruling(who("ruler"), "a", 1, Outcome::Resolved);
    assert_eq!(s.rule(999, r), Err(RuleError::UnknownIssue));
    let r = ruling(who("ruler"), "zz", 1, Outcome::Resolved);
    assert_eq!(s.rule(i, r), Err(RuleError::UnknownSection));
    let bad = s.raise(
        who("critic"),
        Target::Section(sec("zz")),
        Severity::Minor,
        "x",
    );
    assert_eq!(bad, Err(RuleError::UnknownSection));
}
