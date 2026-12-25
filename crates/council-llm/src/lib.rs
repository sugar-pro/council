//! طبقة النماذج: المال، الميزانية، التسجيل والإعادة، إعادة المحاولة.
//! التواقيع العامة عقدٌ يملكه المراجع.

// مؤقت: احذف السطر التالي عند إتمام T03.
#![allow(unused_variables, unused_imports, unused_mut, dead_code)]

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// جزء من مليون من الدولار. لا `f64` في المال.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MicroUsd(pub u64);

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Price {
    pub input_per_mtok: MicroUsd,
    pub output_per_mtok: MicroUsd,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub model: String,
    pub system: String,
    pub user: String,
    pub max_output_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Response {
    pub text: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("transient: {0}")]
    Transient(String),
    #[error("permanent: {0}")]
    Permanent(String),
    #[error("no recording for {0}")]
    MissingRecording(String),
}

#[async_trait]
pub trait Provider: Send + Sync {
    async fn complete(&self, req: &Request) -> Result<Response, ProviderError>;
}

/// `Final` يستعمل الاحتياطي المحجوز لكتابة النتيجة، و`Round` لا يمسه.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    Round,
    Final,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("budget exceeded")]
pub struct BudgetExceeded;

#[derive(Debug, Default)]
struct Ledger {
    spent: u64,
    reserved: u64,
}

#[derive(Debug, Clone)]
pub struct Budget {
    cap: MicroUsd,
    holdback: MicroUsd,
    ledger: Arc<Mutex<Ledger>>,
}

/// إن أُسقط دون `commit` (خطأ أو إلغاء) يعود المبلغ إلى الميزانية.
#[derive(Debug)]
pub struct Reservation {
    amount: u64,
    ledger: Arc<Mutex<Ledger>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// يعيد المسجل إن وُجد، وإلا يستدعي ويسجل (فلا يُدفع مرتين).
    Record,
    /// لا يستدعي النموذج أبدًا.
    Replay,
}

pub struct Recorded<P> {
    inner: P,
    dir: PathBuf,
    mode: Mode,
}

impl Price {
    /// الكلفة مقرَّبة إلى الأعلى.
    pub fn cost(&self, tokens_in: u64, tokens_out: u64) -> MicroUsd {
        todo!()
    }
}

impl Request {
    /// SHA-256 (hex) لكل حقول الطلب دون التباس بينها.
    pub fn key(&self) -> String {
        todo!()
    }
}

impl Budget {
    pub fn new(cap: MicroUsd, holdback: MicroUsd) -> Self {
        todo!()
    }

    pub fn reserve(&self, estimate: MicroUsd, lane: Lane) -> Result<Reservation, BudgetExceeded> {
        todo!()
    }

    pub fn spent(&self) -> MicroUsd {
        todo!()
    }
}

impl Reservation {
    /// يسجل الكلفة الفعلية، ولو تجاوزت التقدير.
    pub fn commit(mut self, actual: MicroUsd) {
        todo!()
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        todo!()
    }
}

impl<P: Provider> Recorded<P> {
    pub fn new(inner: P, dir: PathBuf, mode: Mode) -> Self {
        todo!()
    }
}

#[async_trait]
impl<P: Provider> Provider for Recorded<P> {
    async fn complete(&self, req: &Request) -> Result<Response, ProviderError> {
        todo!()
    }
}

/// يعيد المحاولة للأخطاء العابرة فقط، بتأخير يتضاعف. `attempts` يشمل المحاولة الأولى.
pub async fn with_retry<P: Provider + ?Sized>(
    provider: &P,
    req: &Request,
    attempts: u32,
    base_delay: Duration,
) -> Result<Response, ProviderError> {
    todo!()
}
