//! T03 — المال والميزانية والإعادة والمحاولة. ملف محمي.
use async_trait::async_trait;
use council_llm::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

fn usd(micro: u64) -> MicroUsd {
    MicroUsd(micro)
}
fn req(user: &str) -> Request {
    Request {
        model: "m".into(),
        system: "s".into(),
        user: user.into(),
        max_output_tokens: 10,
    }
}

/// يفشل `fail` مرة بالخطأ المعطى ثم ينجح، ويعدّ الاستدعاءات.
#[derive(Clone)]
struct Fake {
    calls: Arc<AtomicU32>,
    fail: u32,
    transient: bool,
}
impl Fake {
    fn new(fail: u32, transient: bool) -> Self {
        Self {
            calls: Arc::default(),
            fail,
            transient,
        }
    }
    fn calls(&self) -> u32 {
        self.calls.load(Ordering::SeqCst)
    }
}
#[async_trait]
impl Provider for Fake {
    async fn complete(&self, _: &Request) -> Result<Response, ProviderError> {
        if self.calls.fetch_add(1, Ordering::SeqCst) < self.fail {
            return Err(if self.transient {
                ProviderError::Transient("429".into())
            } else {
                ProviderError::Permanent("401".into())
            });
        }
        Ok(Response {
            text: "ok".into(),
            tokens_in: 1,
            tokens_out: 1,
        })
    }
}

#[test]
fn cost_is_exact_and_rounds_up() {
    let p = Price {
        input_per_mtok: usd(3_000_000),
        output_per_mtok: usd(15_000_000),
    };
    assert_eq!(p.cost(1_000, 1_000), usd(18_000));
    let cheap = Price {
        input_per_mtok: usd(1),
        output_per_mtok: usd(0),
    };
    assert_eq!(cheap.cost(1, 0), usd(1));
}

#[test]
fn request_key_has_no_field_ambiguity() {
    let a = Request {
        system: "ab".into(),
        user: "c".into(),
        ..req("")
    };
    let b = Request {
        system: "a".into(),
        user: "bc".into(),
        ..req("")
    };
    assert_ne!(a.key(), b.key());
    assert_eq!(a.key().len(), 64);
    assert_eq!(a.key(), a.clone().key());
}

#[test]
fn round_lane_cannot_touch_holdback() {
    let b = Budget::new(usd(100), usd(20));
    assert!(b.reserve(usd(81), Lane::Round).is_err());
    let r = b.reserve(usd(80), Lane::Round).unwrap();
    let f = b.reserve(usd(20), Lane::Final).unwrap();
    assert!(b.reserve(usd(1), Lane::Final).is_err());
    drop((r, f));
}

#[test]
fn dropped_reservation_is_released_and_commit_is_recorded() {
    let b = Budget::new(usd(100), usd(0));
    drop(b.reserve(usd(100), Lane::Round).unwrap());
    let r = b.reserve(usd(100), Lane::Round).unwrap();
    r.commit(usd(30));
    assert_eq!(b.spent(), usd(30));
    assert!(b.reserve(usd(71), Lane::Round).is_err());
    assert!(b.reserve(usd(70), Lane::Round).is_ok());
}

#[test]
fn concurrent_reservations_never_exceed_cap() {
    let b = Budget::new(usd(100), usd(0));
    let held: Vec<_> = (0..32)
        .map(|_| {
            let b = b.clone();
            std::thread::spawn(move || b.reserve(usd(10), Lane::Round))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|h| h.join().unwrap())
        .collect();
    assert_eq!(held.iter().filter(|r| r.is_ok()).count(), 10);
}

#[tokio::test]
async fn record_pays_once_and_replay_never_calls() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(0, true);
    let rec = Recorded::new(fake.clone(), dir.path().into(), Mode::Record);
    let first = rec.complete(&req("q")).await.unwrap();
    assert_eq!(rec.complete(&req("q")).await.unwrap(), first);
    assert_eq!(fake.calls(), 1);

    let other = Fake::new(0, true);
    let replay = Recorded::new(other.clone(), dir.path().into(), Mode::Replay);
    assert_eq!(replay.complete(&req("q")).await.unwrap(), first);
    let miss = replay.complete(&req("new")).await;
    assert_eq!(miss, Err(ProviderError::MissingRecording(req("new").key())));
    assert_eq!(other.calls(), 0);
}

#[tokio::test]
async fn failures_are_not_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let fake = Fake::new(1, true);
    let rec = Recorded::new(fake.clone(), dir.path().into(), Mode::Record);
    assert!(rec.complete(&req("q")).await.is_err());
    assert!(rec.complete(&req("q")).await.is_ok());
    assert_eq!(fake.calls(), 2);
}

#[tokio::test]
async fn retries_transient_only() {
    let ms = Duration::from_millis(1);
    let flaky = Fake::new(2, true);
    assert!(with_retry(&flaky, &req("q"), 3, ms).await.is_ok());
    assert_eq!(flaky.calls(), 3);
    let down = Fake::new(9, true);
    assert!(with_retry(&down, &req("q"), 3, ms).await.is_err());
    assert_eq!(down.calls(), 3);
    let denied = Fake::new(9, false);
    assert!(with_retry(&denied, &req("q"), 3, ms).await.is_err());
    assert_eq!(denied.calls(), 1);
}

#[derive(Clone)]
struct SlowBig;
#[async_trait]
impl Provider for SlowBig {
    async fn complete(&self, _: &Request) -> Result<Response, ProviderError> {
        tokio::time::sleep(Duration::from_millis(2)).await;
        Ok(Response {
            text: "x".repeat(200_000),
            tokens_in: 1,
            tokens_out: 1,
        })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_identical_requests_never_lose_a_paid_answer() {
    for i in 0..80 {
        let dir = tempfile::tempdir().unwrap();
        let rec = Arc::new(Recorded::new(SlowBig, dir.path().into(), Mode::Record));
        let tasks: Vec<_> = (0..4)
            .map(|_| {
                let (rec, q) = (rec.clone(), req(&i.to_string()));
                tokio::spawn(async move { rec.complete(&q).await })
            })
            .collect();
        for t in tasks {
            assert_eq!(t.await.unwrap().unwrap().text.len(), 200_000);
        }
    }
}
