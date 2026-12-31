//! T07 — الخادم المحلي، على أعضاء وهميين. ملف محمي.
use async_trait::async_trait;
use council_app::server::*;
use council_app::*;
use council_llm::*;
use reqwest::{header, StatusCode};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

const EXAMPLE: &str = include_str!("../../../council.example.toml");
const TOKEN: &str = "t0ken";
const DRAFT: &str = r#"{"sections":{"context":"<img src=x onerror=alert(1)>","options":"أ أو ب","recommendation":"أ"}}"#;
const OBJECT: &str =
    r#"{"issues":[{"section":"recommendation","severity":"major","text":"لماذا أ؟"}]}"#;
const REVISE: &str = r#"{"sections":{"recommendation":"أ للأسباب التالية"}}"#;
const RESOLVE: &str = r#"{"rulings":[{"issue":1,"section":"recommendation","outcome":"resolved"}],"reviewed":["context","options","recommendation"]}"#;

/// `None` في القائمة = خطأ مزوّد.
#[derive(Default)]
struct Script {
    replies: Mutex<VecDeque<Option<String>>>,
    calls: AtomicUsize,
    delay_ms: AtomicUsize,
}
impl Script {
    fn add(&self, reply: &str) {
        self.replies.lock().unwrap().push_back(Some(reply.into()));
    }
    fn fail(&self) {
        self.replies.lock().unwrap().push_back(None);
    }
    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}
struct Fake(Arc<Script>);
#[async_trait]
impl Provider for Fake {
    async fn complete(&self, _: &Request) -> Result<Response, ProviderError> {
        let wait = self.0.delay_ms.load(Ordering::SeqCst) as u64;
        tokio::time::sleep(Duration::from_millis(wait)).await;
        self.0.calls.fetch_add(1, Ordering::SeqCst);
        let next = self.0.replies.lock().unwrap().pop_front().flatten();
        match next {
            Some(text) => Ok(Response {
                text,
                tokens_in: 1000,
                tokens_out: 1000,
            }),
            None => Err(ProviderError::Permanent("down".into())),
        }
    }
}

struct Members {
    advisor: Arc<Script>,
    critic: Arc<Script>,
    ruler: Arc<Script>,
}
impl Members {
    fn full_round(&self) {
        self.advisor.add(DRAFT);
        self.critic.add(OBJECT);
        self.advisor.add(REVISE);
        self.ruler.add(RESOLVE);
    }
}

fn members() -> (Members, Arc<Engine>) {
    let scripts: [Arc<Script>; 3] = Default::default();
    let mut providers: BTreeMap<String, Arc<dyn Provider>> = BTreeMap::new();
    for (id, s) in ["advisor", "critic", "ruler"].iter().zip(&scripts) {
        providers.insert(id.to_string(), Arc::new(Fake(s.clone())));
    }
    let engine = Engine::new(parse_config(EXAMPLE).unwrap(), providers).unwrap();
    let [advisor, critic, ruler] = scripts;
    (
        Members {
            advisor,
            critic,
            ruler,
        },
        Arc::new(engine.with_retry_delay(Duration::from_millis(1))),
    )
}

struct Web {
    base: String,
    http: reqwest::Client,
}
impl Web {
    async fn start(db: PathBuf, engine: Arc<Engine>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(serve(
            App {
                db,
                engine,
                token: TOKEN.into(),
            },
            listener,
        ));
        Web {
            base,
            http: reqwest::Client::builder().no_proxy().build().unwrap(),
        }
    }
    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let url = format!("{}{path}", self.base);
        let r = self
            .http
            .post(url)
            .bearer_auth(TOKEN)
            .json(&body)
            .send()
            .await
            .unwrap();
        (r.status(), r.json().await.unwrap_or(Value::Null))
    }
    async fn get(&self, path: &str) -> (StatusCode, String) {
        let url = format!("{}{path}", self.base);
        let r = self.http.get(url).bearer_auth(TOKEN).send().await.unwrap();
        (r.status(), r.text().await.unwrap())
    }
    async fn view(&self, id: &str) -> Value {
        serde_json::from_str(&self.get(&format!("/api/sessions/{id}")).await.1).unwrap()
    }
    async fn settled(&self, id: &str) -> Value {
        for _ in 0..500 {
            let v = self.view(id).await;
            if v["running"] == false {
                return v;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the round never finished");
    }
    async fn consult(&self, question: &str) -> String {
        let (status, v) = self
            .post(
                "/api/sessions",
                json!({"template": "consult", "question": question}),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{v}");
        v["id"].as_str().unwrap().to_string()
    }
}

async fn web() -> (tempfile::TempDir, Web, Members) {
    let dir = tempfile::tempdir().unwrap();
    let (m, engine) = members();
    let web = Web::start(dir.path().join("c.db"), engine).await;
    (dir, web, m)
}

#[tokio::test]
async fn the_page_is_arabic_and_locked_down() {
    let (_d, web, _m) = web().await;
    let r = web.http.get(format!("{}/", web.base)).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let csp = r.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .to_string();
    for part in [
        "default-src 'none'",
        "script-src 'self'",
        "connect-src 'self'",
    ] {
        assert!(csp.contains(part), "{csp}");
    }
    assert!(!csp.contains("unsafe"), "{csp}");
    let html = r.text().await.unwrap();
    assert!(
        html.contains("lang=\"ar\"") && html.contains("dir=\"rtl\"") && html.contains("viewport")
    );
    assert_eq!(
        html.matches("<script").count(),
        html.matches("<script src=").count(),
        "no inline script"
    );
    let js = web
        .http
        .get(format!("{}/app.js", web.base))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(js.len() > 1000, "the page must actually work");
    for banned in [
        "innerHTML",
        "outerHTML",
        "insertAdjacentHTML",
        "document.write",
        "eval(",
        "new Function",
    ] {
        assert!(!js.contains(banned), "{banned}");
    }
    for needed in [
        "/api/sessions",
        "approve",
        "dismiss",
        "resolve",
        "say",
        "continue",
        "export",
        "textContent",
    ] {
        assert!(js.contains(needed), "{needed}");
    }
    assert_eq!(
        web.http
            .get(format!("{}/style.css", web.base))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn the_api_needs_the_token_and_the_local_host_name() {
    let (_d, web, _m) = web().await;
    let url = format!("{}/api/sessions", web.base);
    for request in [
        web.http.get(&url),
        web.http.get(&url).bearer_auth("wrong"),
        web.http.get(&url).bearer_auth("t0ke"),
    ] {
        assert_eq!(
            request.send().await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let rebound = web
        .http
        .get(&url)
        .bearer_auth(TOKEN)
        .header(header::HOST, "evil.example");
    assert_eq!(
        rebound.send().await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    let preflight = web
        .http
        .request(reqwest::Method::OPTIONS, &url)
        .send()
        .await
        .unwrap();
    assert!(!preflight
        .headers()
        .contains_key("access-control-allow-origin"));
}

#[tokio::test]
async fn it_never_listens_beyond_this_machine() {
    let dir = tempfile::tempdir().unwrap();
    let (_m, engine) = members();
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let app = App {
        db: dir.path().join("c.db"),
        engine,
        token: TOKEN.into(),
    };
    let served = tokio::time::timeout(Duration::from_secs(2), serve(app, listener)).await;
    assert!(served.expect("serve must return at once").is_err());
    let (a, b) = (new_token().unwrap(), new_token().unwrap());
    assert!(a.len() == 64 && a.chars().all(|c| c.is_ascii_hexdigit()) && a != b);
}

#[tokio::test]
async fn a_consultation_from_question_to_approval() {
    let (_d, web, m) = web().await;
    m.full_round();
    let id = web.consult("أيهما أختار؟").await;
    let v = web.settled(&id).await;
    let ids: Vec<_> = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["id"].clone())
        .collect();
    assert_eq!(
        ids,
        ["context", "options", "recommendation"],
        "template order"
    );
    assert_eq!(v["sections"][2]["title"], "التوصية");
    assert_eq!(
        v["sections"][0]["body"], "<img src=x onerror=alert(1)>",
        "data is not altered"
    );
    assert_eq!(v["issues"][0]["state"], "resolved");
    assert_eq!(v["issues"][0]["by"], "critic");
    assert_eq!(v["messages"], json!(["أيهما أختار؟"]));
    assert_eq!(
        (v["ready"].clone(), v["approval"].clone()),
        (json!(true), json!("none"))
    );
    assert_eq!(v["cost_usd"], "0.0720");

    let revision = v["revision"].as_u64().unwrap();
    let path = format!("/api/sessions/{id}/approve");
    assert_eq!(
        web.post(&path, json!({"revision": revision - 1})).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        web.post(&path, json!({"revision": revision})).await.0,
        StatusCode::OK
    );
    assert_eq!(web.view(&id).await["approval"], "clean");

    let (status, md) = web.get(&format!("/api/sessions/{id}/export")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        md.contains("التوصية") && md.contains("أ للأسباب التالية"),
        "{md}"
    );
    let list: Value = serde_json::from_str(&web.get("/api/sessions").await.1).unwrap();
    assert_eq!(list, json!([{"id": id, "title": "أيهما أختار؟"}]));
}

#[tokio::test]
async fn the_round_runs_in_the_background_and_blocks_changes() {
    let (_d, web, m) = web().await;
    m.full_round();
    m.advisor.delay_ms.store(400, Ordering::SeqCst);
    let started = Instant::now();
    let id = web.consult("q").await;
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "the request must not wait for the models"
    );
    assert_eq!(web.view(&id).await["running"], true);
    for (path, body) in [
        ("say", json!({"text": "x"})),
        ("continue", json!({})),
        ("approve", json!({"revision": 0})),
        (
            "issues",
            json!({"section": null, "severity": "minor", "text": "x"}),
        ),
    ] {
        let status = web
            .post(&format!("/api/sessions/{id}/{path}"), body)
            .await
            .0;
        assert_eq!(status, StatusCode::CONFLICT, "{path}");
    }
    assert_eq!(web.settled(&id).await["ready"], true);
    assert_eq!(m.advisor.calls(), 2);
}

#[tokio::test]
async fn the_owner_objects_dismisses_and_resolves() {
    let (_d, web, m) = web().await;
    m.full_round();
    let id = web.consult("q").await;
    web.settled(&id).await;
    let base = format!("/api/sessions/{id}/issues");
    let objection = json!({"section": "options", "severity": "fatal", "text": "ناقص"});
    assert_eq!(web.post(&base, objection.clone()).await.0, StatusCode::OK);
    let v = web.view(&id).await;
    assert_eq!(
        (v["issues"][1]["by"].clone(), v["ready"].clone()),
        (json!("owner"), json!(false))
    );
    assert_eq!(
        web.post(&format!("{base}/2/dismiss"), json!({})).await.0,
        StatusCode::OK
    );
    assert_eq!(web.view(&id).await["issues"][1]["state"], "dismissed");
    assert!(
        web.get(&format!("/api/sessions/{id}/export"))
            .await
            .1
            .contains("ناقص"),
        "still a dispute"
    );
    assert_eq!(web.post(&base, objection).await.0, StatusCode::OK);
    assert_eq!(
        web.post(&format!("{base}/3/resolve"), json!({"section": "options"}))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(web.view(&id).await["ready"], true);
    assert_eq!(
        web.post(&format!("{base}/99/dismiss"), json!({})).await.0,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn bad_requests_are_refused() {
    let (_d, web, _m) = web().await;
    let new = "/api/sessions";
    assert_eq!(
        web.post(new, json!({"template": "nope", "question": "q"}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        web.post(new, json!({"template": "consult", "question": "  "}))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let huge = json!({"template": "consult", "question": "x".repeat(70_000)});
    assert_eq!(web.post(new, huge).await.0, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(web.get("/api/sessions/nope").await.0, StatusCode::NOT_FOUND);
    assert_eq!(
        web.post("/api/sessions/nope/say", json!({"text": "x"}))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        web.post("/api/sessions/nope/continue", json!({})).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(web.get("/api/sessions").await.1, "[]");
}

#[tokio::test]
async fn failures_are_shown_and_continue_finishes_the_round_even_after_a_restart() {
    for who in ["critic", "revise"] {
        let dir = tempfile::tempdir().unwrap();
        let (m, engine) = members();
        let web = Web::start(dir.path().join("c.db"), engine).await;
        m.advisor.add(DRAFT);
        if who == "critic" {
            m.critic.fail();
        } else {
            m.critic.add(OBJECT);
            m.advisor.fail();
        }
        m.ruler.add(RESOLVE);
        let id = web.consult("q").await;
        let v = web.settled(&id).await;
        assert!(!v["failures"].as_array().unwrap().is_empty(), "{who}: {v}");
        assert_eq!(
            m.ruler.calls(),
            0,
            "{who}: nothing to judge while a step is unreachable"
        );

        let (m, engine) = members();
        let web = Web::start(dir.path().join("c.db"), engine).await;
        if who == "critic" {
            m.critic.add(OBJECT);
        }
        m.advisor.add(REVISE);
        m.ruler.add(RESOLVE);
        let path = format!("/api/sessions/{id}/continue");
        assert_eq!(web.post(&path, json!({})).await.0, StatusCode::ACCEPTED);
        let v = web.settled(&id).await;
        assert_eq!(v["ready"], true, "{who}: {v}");
        assert_eq!(v["failures"], json!([]));
        let paid = m.advisor.calls() + m.critic.calls() + m.ruler.calls();
        web.post(&path, json!({})).await;
        web.settled(&id).await;
        assert_eq!(
            m.advisor.calls() + m.critic.calls() + m.ruler.calls(),
            paid,
            "a finished round is free"
        );
    }
}
