//! قواعد المجلس: لا شبكة، لا قاعدة بيانات، لا ساعة.
//! التواقيع والأنواع العامة عقدٌ يملكه المراجع. نفّذ أجسام الدوال فقط.

// مؤقت: احذف السطر التالي عند إتمام T02.
#![allow(unused_variables, unused_imports, unused_mut, dead_code)]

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Resolved,
    Upheld,
}

#[derive(Debug, Clone)]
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Session {
    pub required: BTreeSet<SectionId>,
    pub sections: BTreeMap<SectionId, Section>,
    pub issues: BTreeMap<IssueId, Issue>,
    /// تزيد عند كل تغيير في أي قسم.
    pub revision: u32,
    pub approval: Option<Approval>,
}

impl Session {
    pub fn new(required: impl IntoIterator<Item = SectionId>) -> Self {
        todo!()
    }

    /// يكتب قسمًا أو يعدّله ويعيد رقم نسخته. النص نفسه لا يرفع النسخة.
    pub fn edit_section(&mut self, id: SectionId, body: &str, by: Actor) -> u32 {
        todo!()
    }

    pub fn raise(
        &mut self,
        by: Actor,
        target: Target,
        severity: Severity,
        text: &str,
    ) -> Result<IssueId, RuleError> {
        todo!()
    }

    pub fn rule(&mut self, id: IssueId, r: Ruling) -> Result<(), RuleError> {
        todo!()
    }

    pub fn owner_dismiss(&mut self, id: IssueId) -> Result<(), RuleError> {
        todo!()
    }

    /// ما يجب أن يظهر في الوثيقة كخلاف.
    pub fn disputes(&self) -> Vec<IssueId> {
        todo!()
    }

    pub fn record_review(
        &mut self,
        section: &SectionId,
        revision: u32,
        by: Actor,
    ) -> Result<(), RuleError> {
        todo!()
    }

    pub fn readiness(&self) -> Readiness {
        todo!()
    }

    /// قرار المالك وحده. `seen` رقم نسخة الوثيقة التي رآها.
    pub fn approve(&mut self, seen: u32) -> Result<Approval, RuleError> {
        todo!()
    }
}
