//! تخزين الجلسات: سجل أحداث في SQLite، إضافة فقط.
//! التواقيع والأنواع العامة وأسماء الجداول (`events`, `calls`) عقدٌ يملكه المراجع.

// مؤقت: احذف السطر التالي عند إتمام T04.
#![allow(unused_variables, unused_imports, dead_code)]

use council_core::{Actor, IssueId, RuleError, Ruling, SectionId, Session, Severity, Target};
use council_llm::{MicroUsd, Response};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// كل تغيير في الجلسة حدث. لا تُخزَّن الجلسة نفسها، بل تُعاد من أحداثها.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Event {
    SectionEdited {
        section: SectionId,
        body: String,
        by: Actor,
    },
    IssueRaised {
        by: Actor,
        target: Target,
        severity: Severity,
        text: String,
    },
    Ruled {
        issue: IssueId,
        ruling: Ruling,
    },
    Dismissed {
        issue: IssueId,
    },
    Reviewed {
        section: SectionId,
        revision: u32,
        by: Actor,
    },
    Approved {
        seen: u32,
    },
}

/// استدعاء نموذج دُفع ثمنه. `step` معرّف الخطوة داخل الجلسة، وليس تجزئة الطلب.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallRecord {
    pub request_key: String,
    pub response: Response,
    pub cost: MicroUsd,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    #[error("session already exists")]
    Exists,
    #[error("session not found")]
    NotFound,
    #[error("rule violation: {0}")]
    Rule(#[from] RuleError),
    #[error("step already recorded with a different request")]
    StepConflict,
    #[error("corrupt data: {0}")]
    Corrupt(String),
    #[error("database: {0}")]
    Db(String),
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// يفتح الملف أو ينشئه، وينتظر القفل بدل الفشل فورًا.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        todo!()
    }

    /// `Exists` إن كان المعرّف مستعملًا.
    pub fn create(&mut self, id: &str, required: &[SectionId]) -> Result<(), StoreError> {
        todo!()
    }

    /// يتحقق من الحدث على أحدث حالة ثم يحفظه، في معاملة واحدة. المرفوض لا يُحفظ.
    pub fn append(&mut self, id: &str, event: &Event) -> Result<Session, StoreError> {
        todo!()
    }

    /// يعيد بناء الجلسة من أحداثها.
    pub fn load(&self, id: &str) -> Result<Session, StoreError> {
        todo!()
    }

    /// بترتيب الإضافة.
    pub fn events(&self, id: &str) -> Result<Vec<Event>, StoreError> {
        todo!()
    }

    /// الخطوة نفسها بالطلب نفسه لا تفعل شيئًا؛ بطلب مختلف `StepConflict`.
    pub fn record_call(
        &mut self,
        id: &str,
        step: &str,
        rec: &CallRecord,
    ) -> Result<(), StoreError> {
        todo!()
    }

    /// استدعاء محفوظ لهذه الخطوة إن وُجد.
    pub fn call(&self, id: &str, step: &str) -> Result<Option<CallRecord>, StoreError> {
        todo!()
    }

    /// مجموع كلفة استدعاءات الجلسة.
    pub fn spent(&self, id: &str) -> Result<MicroUsd, StoreError> {
        todo!()
    }
}
