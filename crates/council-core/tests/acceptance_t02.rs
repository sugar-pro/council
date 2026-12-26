//! T02 — الجاهزية والاعتماد. ملف محمي.
use council_core::*;

fn sec(n: &str) -> SectionId {
    SectionId(n.into())
}
fn who(n: &str) -> Actor {
    Actor::Member(MemberId(n.into()))
}
fn reviewed() -> Session {
    let mut s = Session::new([sec("a")]);
    s.edit_section(sec("a"), "text", who("advisor"));
    s.record_review(&sec("a"), 1, who("critic")).unwrap();
    s
}

#[test]
fn author_review_does_not_count() {
    let mut s = Session::new([sec("a")]);
    s.edit_section(sec("a"), "text", who("advisor"));
    let r = s.record_review(&sec("a"), 1, who("advisor"));
    assert_eq!(r, Err(RuleError::SelfRuling));
    assert_eq!(s.readiness().unreviewed, vec![sec("a")]);
}

#[test]
fn edit_after_review_needs_new_review() {
    let mut s = reviewed();
    assert!(s.readiness().is_ready());
    s.edit_section(sec("a"), "changed", who("advisor"));
    assert_eq!(s.readiness().unreviewed, vec![sec("a")]);
    let old = s.record_review(&sec("a"), 1, who("critic"));
    assert_eq!(old, Err(RuleError::StaleRevision));
}

#[test]
fn absent_or_blank_required_section_is_missing() {
    let mut s = Session::new([sec("a"), sec("b")]);
    s.edit_section(sec("a"), "   ", who("advisor"));
    assert_eq!(s.readiness().missing, vec![sec("a"), sec("b")]);
}

#[test]
fn only_serious_issues_block() {
    let mut s = reviewed();
    s.raise(who("critic"), Target::Document, Severity::Minor, "style")
        .unwrap();
    assert!(s.readiness().is_ready());
    let i = s
        .raise(who("critic"), Target::Document, Severity::Major, "gap")
        .unwrap();
    assert_eq!(s.readiness().open_serious, vec![i]);
}

#[test]
fn approval_is_explicit_current_and_honest() {
    let mut s = reviewed();
    assert_eq!(s.approval(), None);
    assert_eq!(s.approve(s.revision() + 1), Err(RuleError::StaleRevision));
    assert_eq!(s.approve(s.revision()), Ok(Approval::Clean));
    let i = s
        .raise(Actor::Owner, Target::Document, Severity::Major, "wait")
        .unwrap();
    assert_eq!(s.approval(), None, "a new issue cancels approval");
    assert_eq!(
        s.approve(s.revision()),
        Ok(Approval::WithOpenIssues(vec![i]))
    );
    s.edit_section(sec("a"), "changed", who("advisor"));
    assert_eq!(s.approval(), None, "an edit cancels approval");
}

#[test]
fn incomplete_document_is_never_clean() {
    let mut s = Session::new([sec("a")]);
    assert_eq!(s.approve(0), Ok(Approval::WithOpenIssues(vec![])));
}

#[test]
fn approval_of_a_view_older_than_any_issue_change_is_refused() {
    let mut s = reviewed();
    let seen = s.revision();
    let i = s
        .raise(who("critic"), Target::Document, Severity::Fatal, "new")
        .unwrap();
    assert_eq!(s.approve(seen), Err(RuleError::StaleRevision));

    let seen = s.revision();
    let ruling = Ruling {
        by: who("ruler"),
        section: sec("a"),
        revision: 1,
        outcome: Outcome::Upheld,
    };
    s.rule(i, ruling.clone()).unwrap();
    assert_eq!(
        s.revision(),
        seen,
        "upholding changes nothing the owner sees"
    );
    s.rule(
        i,
        Ruling {
            outcome: Outcome::Resolved,
            ..ruling
        },
    )
    .unwrap();
    assert_eq!(s.approve(seen), Err(RuleError::StaleRevision));

    let j = s
        .raise(who("critic"), Target::Document, Severity::Major, "two")
        .unwrap();
    let seen = s.revision();
    s.owner_dismiss(j).unwrap();
    assert_eq!(s.approve(seen), Err(RuleError::StaleRevision));
    assert_eq!(s.approve(s.revision()), Ok(Approval::Clean));
}
