//! قواعد المجلس: لا شبكة، لا قاعدة بيانات، لا ساعة.
//! التواقيع والأنواع العامة عقدٌ يملكه المراجع. نفّذ أجسام الدوال فقط.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SectionId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MemberId(pub String);

pub type IssueId = u32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Actor {
    Owner,
    Member(MemberId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Fatal,
    Major,
    Minor,
}

/// `Document` للأمور الغائبة التي لا تخص قسمًا قائمًا.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Section(SectionId),
    Document,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IssueState {
    Open,
    /// مربوط بالقسم الذي عالج الاعتراض وبنسخته.
    Resolved {
        section: SectionId,
        revision: u32,
    },
    DismissedByOwner,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Issue {
    pub id: IssueId,
    pub raised_by: Actor,
    pub target: Target,
    pub severity: Severity,
    pub text: String,
    pub state: IssueState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Section {
    pub id: SectionId,
    pub body: String,
    pub revision: u32,
    /// كل عضو كتب في هذا القسم في أي نسخة.
    pub authors: BTreeSet<MemberId>,
    pub reviewed_revision: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Resolved,
    Upheld,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ruling {
    pub by: Actor,
    pub section: SectionId,
    pub revision: u32,
    pub outcome: Outcome,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    #[error("unknown issue")]
    UnknownIssue,
    #[error("unknown section")]
    UnknownSection,
    #[error("stale revision")]
    StaleRevision,
    #[error("only the owner may close an owner issue")]
    OwnerOnly,
    #[error("an author cannot judge their own section")]
    SelfRuling,
    #[error("ruling names a different section than the issue")]
    WrongSection,
    #[error("issue is not open")]
    NotOpen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Readiness {
    /// اعتراضات Fatal/Major مفتوحة.
    pub open_serious: Vec<IssueId>,
    /// أقسام لم يراجع غيرُ مؤلفيها نسختَها الحالية.
    pub unreviewed: Vec<SectionId>,
    /// أقسام مطلوبة غائبة أو فارغة.
    pub missing: Vec<SectionId>,
}

impl Readiness {
    pub fn is_ready(&self) -> bool {
        self.open_serious.is_empty() && self.unreviewed.is_empty() && self.missing.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Approval {
    Clean,
    /// الاعتراضات الجوهرية التي كانت مفتوحة، أو لا شيء إن كان النقص غيرها.
    WithOpenIssues(Vec<IssueId>),
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Session {
    required: BTreeSet<SectionId>,
    sections: BTreeMap<SectionId, Section>,
    issues: BTreeMap<IssueId, Issue>,
    /// تزيد عند كل تغيير يراه المالك: نص، أو اعتراض جديد، أو تغير حالة اعتراض.
    revision: u32,
    approval: Option<Approval>,
}

impl Session {
    pub fn required(&self) -> &BTreeSet<SectionId> {
        &self.required
    }
    pub fn sections(&self) -> &BTreeMap<SectionId, Section> {
        &self.sections
    }
    pub fn issues(&self) -> &BTreeMap<IssueId, Issue> {
        &self.issues
    }
    pub fn revision(&self) -> u32 {
        self.revision
    }
    pub fn approval(&self) -> Option<&Approval> {
        self.approval.as_ref()
    }

    pub fn new(required: impl IntoIterator<Item = SectionId>) -> Self {
        Self {
            required: required.into_iter().collect(),
            ..Default::default()
        }
    }

    /// يكتب قسمًا أو يعدّله ويعيد رقم نسخته. النص نفسه لا يرفع النسخة.
    pub fn edit_section(&mut self, id: SectionId, body: &str, by: Actor) -> u32 {
        if let Some(section) = self.sections.get(&id) {
            if section.body == body {
                return section.revision;
            }
        }
        self.revision = self.revision.saturating_add(1);
        self.approval = None;
        for issue in self.issues.values_mut() {
            if matches!(&issue.state, IssueState::Resolved { section, .. } if section == &id) {
                issue.state = IssueState::Open;
            }
        }
        let section = self.sections.entry(id.clone()).or_insert_with(|| Section {
            id: id.clone(),
            body: String::new(),
            revision: 0,
            authors: BTreeSet::new(),
            reviewed_revision: None,
        });
        section.body = body.to_owned();
        section.revision = section.revision.saturating_add(1);
        if let Actor::Member(member) = by {
            section.authors.insert(member);
        }
        section.revision
    }

    pub fn raise(
        &mut self,
        by: Actor,
        target: Target,
        severity: Severity,
        text: &str,
    ) -> Result<IssueId, RuleError> {
        if let Target::Section(section) = &target {
            if !self.sections.contains_key(section) {
                return Err(RuleError::UnknownSection);
            }
        }
        let id = self
            .issues
            .keys()
            .next_back()
            .map_or(1, |max| max.saturating_add(1));
        self.approval = None;
        self.revision = self.revision.saturating_add(1);
        self.issues.insert(
            id,
            Issue {
                id,
                raised_by: by,
                target,
                severity,
                text: text.to_owned(),
                state: IssueState::Open,
            },
        );
        Ok(id)
    }

    pub fn rule(&mut self, id: IssueId, r: Ruling) -> Result<(), RuleError> {
        let issue = self.issues.get(&id).ok_or(RuleError::UnknownIssue)?;
        if issue.state != IssueState::Open {
            return Err(RuleError::NotOpen);
        }
        let section = self
            .sections
            .get(&r.section)
            .ok_or(RuleError::UnknownSection)?;
        if let Target::Section(target) = &issue.target {
            if target != &r.section {
                return Err(RuleError::WrongSection);
            }
        }
        // `OwnerOnly` يمنع الإغلاقَ (`Resolved`) لا الحكمَ بالإبقاء (`Upheld`).
        if r.outcome == Outcome::Resolved && issue.raised_by == Actor::Owner && r.by != Actor::Owner
        {
            return Err(RuleError::OwnerOnly);
        }
        if let Actor::Member(member) = &r.by {
            if section.authors.contains(member) {
                return Err(RuleError::SelfRuling);
            }
        }
        if r.revision != section.revision {
            return Err(RuleError::StaleRevision);
        }
        if r.outcome == Outcome::Resolved {
            if let Some(issue) = self.issues.get_mut(&id) {
                issue.state = IssueState::Resolved {
                    section: r.section.clone(),
                    revision: r.revision,
                };
                self.revision = self.revision.saturating_add(1);
            }
        }
        Ok(())
    }

    pub fn owner_dismiss(&mut self, id: IssueId) -> Result<(), RuleError> {
        let issue = self.issues.get_mut(&id).ok_or(RuleError::UnknownIssue)?;
        if issue.state != IssueState::Open {
            return Err(RuleError::NotOpen);
        }
        issue.state = IssueState::DismissedByOwner;
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// ما يجب أن يظهر في الوثيقة كخلاف.
    pub fn disputes(&self) -> Vec<IssueId> {
        self.issues
            .values()
            .filter(|issue| !matches!(issue.state, IssueState::Resolved { .. }))
            .map(|issue| issue.id)
            .collect()
    }

    pub fn record_review(
        &mut self,
        section: &SectionId,
        revision: u32,
        by: Actor,
    ) -> Result<(), RuleError> {
        let section_data = self
            .sections
            .get(section)
            .ok_or(RuleError::UnknownSection)?;
        if let Actor::Member(member) = &by {
            if section_data.authors.contains(member) {
                return Err(RuleError::SelfRuling);
            }
        }
        if revision != section_data.revision {
            return Err(RuleError::StaleRevision);
        }
        if let Some(section_data) = self.sections.get_mut(section) {
            section_data.reviewed_revision = Some(revision);
        }
        Ok(())
    }

    pub fn readiness(&self) -> Readiness {
        let open_serious = self
            .issues
            .values()
            .filter(|issue| issue.state == IssueState::Open && issue.severity != Severity::Minor)
            .map(|issue| issue.id)
            .collect();
        let unreviewed = self
            .sections
            .values()
            .filter(|section| section.reviewed_revision != Some(section.revision))
            .map(|section| section.id.clone())
            .collect();
        let missing = self
            .required
            .iter()
            .filter(|id| match self.sections.get(*id) {
                Some(section) => section.body.trim().is_empty(),
                None => true,
            })
            .cloned()
            .collect();
        Readiness {
            open_serious,
            unreviewed,
            missing,
        }
    }

    /// قرار المالك وحده. `seen` رقم نسخة الوثيقة التي رآها.
    pub fn approve(&mut self, seen: u32) -> Result<Approval, RuleError> {
        if seen != self.revision {
            return Err(RuleError::StaleRevision);
        }
        let readiness = self.readiness();
        let approval = if readiness.is_ready() {
            Approval::Clean
        } else {
            Approval::WithOpenIssues(readiness.open_serious)
        };
        self.approval = Some(approval.clone());
        Ok(approval)
    }
}
