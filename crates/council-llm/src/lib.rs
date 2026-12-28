//! طبقة النماذج: المال، الميزانية، التسجيل والإعادة، إعادة المحاولة.
//! التواقيع العامة عقدٌ يملكه المراجع.

mod http;
pub use http::OpenAiCompatible;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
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
        let total = (self.input_per_mtok.0 as u128)
            .saturating_mul(tokens_in as u128)
            .saturating_add((self.output_per_mtok.0 as u128).saturating_mul(tokens_out as u128));
        let quotient = total / 1_000_000;
        let rounded = if total % 1_000_000 == 0 {
            quotient
        } else {
            quotient.saturating_add(1)
        };
        MicroUsd(match u64::try_from(rounded) {
            Ok(value) => value,
            Err(_) => u64::MAX,
        })
    }
}

impl Request {
    /// SHA-256 (hex) لكل حقول الطلب دون التباس بينها.
    pub fn key(&self) -> String {
        let mut hasher = Sha256::new();
        for field in [&self.model, &self.system, &self.user] {
            hasher.update((field.len() as u64).to_be_bytes());
            hasher.update(field.as_bytes());
        }
        hasher.update(self.max_output_tokens.to_be_bytes());
        format!("{:x}", hasher.finalize())
    }
}

impl Budget {
    pub fn new(cap: MicroUsd, holdback: MicroUsd) -> Self {
        Self {
            cap,
            holdback,
            ledger: Arc::new(Mutex::new(Ledger::default())),
        }
    }

    pub fn reserve(&self, estimate: MicroUsd, lane: Lane) -> Result<Reservation, BudgetExceeded> {
        let mut ledger = match self.ledger.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        let limit = match lane {
            Lane::Round => self.cap.0.saturating_sub(self.holdback.0),
            Lane::Final => self.cap.0,
        };
        let used = ledger.spent.saturating_add(ledger.reserved);
        if used.saturating_add(estimate.0) > limit {
            return Err(BudgetExceeded);
        }
        ledger.reserved = ledger.reserved.saturating_add(estimate.0);
        Ok(Reservation {
            amount: estimate.0,
            ledger: Arc::clone(&self.ledger),
        })
    }

    pub fn spent(&self) -> MicroUsd {
        let ledger = match self.ledger.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        MicroUsd(ledger.spent)
    }
}

impl Reservation {
    /// يسجل الكلفة الفعلية، ولو تجاوزت التقدير.
    pub fn commit(mut self, actual: MicroUsd) {
        {
            let mut ledger = match self.ledger.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            ledger.reserved = ledger.reserved.saturating_sub(self.amount);
            ledger.spent = ledger.spent.saturating_add(actual.0);
        }
        self.amount = 0;
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if self.amount == 0 {
            return;
        }
        let mut ledger = match self.ledger.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        ledger.reserved = ledger.reserved.saturating_sub(self.amount);
    }
}

impl<P: Provider> Recorded<P> {
    pub fn new(inner: P, dir: PathBuf, mode: Mode) -> Self {
        Self { inner, dir, mode }
    }
}

#[async_trait]
impl<P: Provider> Provider for Recorded<P> {
    async fn complete(&self, req: &Request) -> Result<Response, ProviderError> {
        let key = req.key();
        let path = self.dir.join(format!("{key}.json"));
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Response>(&text) {
                Ok(response) => return Ok(response),
                Err(error) => {
                    if self.mode == Mode::Replay {
                        return Err(ProviderError::Permanent(format!(
                            "bad recording for {key}: {error}"
                        )));
                    }
                }
            },
            // ملف موجود لا يُقرأ: لا ندفع مرة أخرى بصمت.
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(ProviderError::Permanent(error.to_string()));
            }
            Err(_) => {}
        }
        if self.mode == Mode::Replay {
            return Err(ProviderError::MissingRecording(key));
        }
        let response = self.inner.complete(req).await?;
        std::fs::create_dir_all(&self.dir)
            .map_err(|error| ProviderError::Permanent(error.to_string()))?;
        let text = serde_json::to_string(&response)
            .map_err(|error| ProviderError::Permanent(error.to_string()))?;
        // اسم مؤقت فريد: طلبان متطابقان متزامنان لا يتشاركان ملفًا.
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let tmp_path = self.dir.join(format!(
            "{key}.{}.{}.tmp",
            std::process::id(),
            TMP_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&tmp_path, &text)
            .map_err(|error| ProviderError::Permanent(error.to_string()))?;
        if let Err(error) = std::fs::rename(&tmp_path, &path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(ProviderError::Permanent(error.to_string()));
        }
        Ok(response)
    }
}

/// يعيد المحاولة للأخطاء العابرة فقط، بتأخير يتضاعف. `attempts` يشمل المحاولة الأولى.
pub async fn with_retry<P: Provider + ?Sized>(
    provider: &P,
    req: &Request,
    attempts: u32,
    base_delay: Duration,
) -> Result<Response, ProviderError> {
    if attempts == 0 {
        return Err(ProviderError::Permanent(
            "attempts must be at least 1".into(),
        ));
    }
    let mut attempt = 0u32;
    let mut delay = base_delay;
    loop {
        attempt += 1;
        match provider.complete(req).await {
            Ok(response) => return Ok(response),
            Err(error @ ProviderError::Transient(_)) => {
                if attempt >= attempts {
                    return Err(error);
                }
                tokio::time::sleep(delay).await;
                delay = match delay.checked_mul(2) {
                    Some(doubled) => doubled,
                    None => Duration::MAX,
                };
            }
            Err(error) => return Err(error),
        }
    }
}
