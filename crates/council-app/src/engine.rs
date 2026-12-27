//! محرك جولة الاستشارة. التواقيع العامة ومعرّفات الخطوات وصيغ JSON عقدٌ يملكه المراجع.
//!
//! الجولة رقم n هي عدد أحداث `Said` في الجلسة. الأولى سؤال المالك، وما بعدها تعقيبه.
//! خطواتها بالترتيب، ومعرّفها في `calls` و`commit_step`:
//! - `r{n}.advise`: المستشار يكتب الأقسام أو يعدّلها.
//! - `r{n}.critique`: الناقد يعترض.
//! - `r{n}.revise`: المستشار يرد، فقط إن وُجد اعتراض جوهري مفتوح.
//! - `r{n}.rule`: الحَكَم (في balanced فقط)، إن وُجد اعتراض مفتوح أو قسم لم يُراجع.
//! - `r{n}.done`: تُثبَّت بلا أحداث إن اكتملت الجولة بلا فشل.
//!
//! إعادة المحاولة بعد JSON غير صالح معرّفها `<الخطوة>.retry`. استدعاء محفوظ لا يُعاد.
//!
//! صيغ الردود (لا حقول غيرها، ويُقبل حول JSON سياج ```):
//! - المستشار: `{"sections":{"<id>":"<body>"},"replies":[{"issue":1,"text":".."}],"questions":[".."]}`
//!   (`replies` و`questions` اختياريان؛ الأقسام من المطلوبة في الجلسة فقط، وكل قسم ≤ 8000 حرف، والأسئلة ≤ 3)
//! - الناقد: `{"issues":[{"section":"<id>"|null,"severity":"fatal|major|minor","text":".."}]}` (≤ 10)
//!   (قسم مجهول أو null يعني اعتراضًا على الوثيقة)
//! - الحَكَم: `{"rulings":[{"issue":1,"section":"<id>","outcome":"resolved|upheld"}],"reviewed":["<id>"]}`
//!
//! رقم النسخة يضعه المحرك لا النموذج. حكم لا تقبله القواعد يُهمل ولا يُفشل الخطوة.
//! كل نص كتبه عضو يصل إلى غيره بين `<<<DATA` و`<<<END>>>`، وأي `<<<` داخله يُبدَّل.
//! المحرك لا يعتمد الوثيقة أبدًا.

// مؤقت: احذف السطر التالي عند إتمام T06.
#![allow(unused_variables, unused_imports, dead_code)]

use council_core::{IssueId, Readiness};
use council_llm::{MicroUsd, Provider};
use council_store::{Store, StoreError};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use crate::Config;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("setup: {0}")]
    Setup(String),
    #[error("no question yet")]
    NoQuestion,
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoundReport {
    pub round: u32,
    /// أسئلة المستشار للمالك في هذه الجولة.
    pub questions: Vec<String>,
    /// معرّفات الأعضاء الذين فشلوا (مزوّد أو JSON).
    pub failures: Vec<String>,
    pub budget_exhausted: bool,
    pub readiness: Readiness,
    pub disputes: Vec<IssueId>,
    /// كلفة الجلسة كلها حتى الآن.
    pub cost: MicroUsd,
}

pub struct Engine {
    config: Config,
    providers: BTreeMap<String, Arc<dyn Provider>>,
    retry_delay: Duration,
}

impl Engine {
    /// مستشار واحد وناقد واحد، وحَكَم واحد في balanced، ومزوّد لكل عضو؛ وإلا `Setup`.
    pub fn new(
        config: Config,
        providers: BTreeMap<String, Arc<dyn Provider>>,
    ) -> Result<Self, EngineError> {
        todo!()
    }

    /// مهلة أول إعادة محاولة للأخطاء العابرة (الافتراضي ثانية، وثلاث محاولات).
    pub fn with_retry_delay(mut self, delay: Duration) -> Self {
        self.retry_delay = delay;
        self
    }

    /// يُكمل الجولة الحالية من حيث وقفت. لا يدفع ثمن استدعاء محفوظ.
    /// قبل كل استدعاء: إن تجاوز المصروف + تقدير الاستدعاء `max_cost` فتوقف.
    pub async fn run(
        &self,
        store: &mut Store,
        session_id: &str,
    ) -> Result<RoundReport, EngineError> {
        todo!()
    }
}
