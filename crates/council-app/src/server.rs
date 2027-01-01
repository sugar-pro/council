//! الخادم المحلي وواجهته. التواقيع ومسارات HTTP وأشكال JSON عقدٌ يملكه المراجع.
//!
//! الأمان: الاستماع على loopback فقط؛ `Host` يجب أن يكون `127.0.0.1:<port>` أو `localhost:<port>` وإلا 403؛
//! كل `/api/*` يتطلب `Authorization: Bearer <token>` وإلا 401؛ لا CORS؛ الجسم ≤ 64 KiB (413)؛
//! والصفحة تُقدَّم مع `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'`.
//! الرمز يصل الصفحة في جزء العنوان `#token=…`، ويبقى في `sessionStorage` للتبويب، ولا يكتبه البرنامج في ملف.
//!
//! الملفات (من `web/` مضمَّنة بـ`include_str!`): `GET /` و`GET /app.js` و`GET /style.css`.
//! الصفحة `lang="ar" dir="rtl"`، دون سكربت مضمَّن، ولا تبني HTML من نص (لا `innerHTML`).
//!
//! المسارات (JSON):
//! - `GET  /api/sessions` → `[{"id","title"}]` بترتيب الإنشاء.
//! - `POST /api/sessions` `{"template","question"}` → `{"id"}`، ويبدأ الجولة في الخلفية.
//! - `GET  /api/sessions/{id}` → `View`.
//! - `POST /api/sessions/{id}/say` `{"text"}` → 202، جولة جديدة.
//! - `POST /api/sessions/{id}/continue` → 202، يُكمل الجولة الحالية (بعد فشل أو إعادة تشغيل).
//! - `POST /api/sessions/{id}/issues` `{"section":id|null,"severity":"fatal|major|minor","text"}` → 200.
//! - `POST /api/sessions/{id}/issues/{n}/dismiss` → 200.
//! - `POST /api/sessions/{id}/issues/{n}/resolve` `{"section"}` → 200 (حكم المالك على النسخة الحالية).
//! - `POST /api/sessions/{id}/approve` `{"revision"}` → 200؛ 409 إن تغيرت الوثيقة أو اعتراضاتها.
//! - `GET  /api/sessions/{id}/export` → Markdown: الأقسام، والخلافات، وحالة الاعتماد.
//!
//! الجولة تعمل في مهمة مستقلة عن الطلب (إغلاق المتصفح لا يقطعها). أثناء عملها على جلسة: أي `POST` عليها 409.
//! النص الفارغ 400، والقالب المجهول 400، والجلسة المجهولة 404.
//!
//! `View`:
//! `{"id","running":bool,"revision":n,"sections":[{"id","title","body","reviewed":bool}],
//!   "issues":[{"id","by","severity","section":id|null,"text","state":"open|resolved|dismissed"}],
//!   "messages":[..],"questions":[..],"failures":[..],"reasons":[..],"budget_exhausted":bool,"error":string|null,
//!   "ready":bool,"approval":"none|clean|with_open_issues","cost_usd":"0.0720"}`
//! حيث `by` = "owner" أو معرّف العضو، و`cost_usd` بأربع خانات عشرية.
//!
//! القوالب (معرّف القسم: عنوانه):
//! - `consult`: context «السياق»، options «الخيارات»، recommendation «التوصية».
//! - `spec`: goal «الهدف»، requirements «المتطلبات»، acceptance «معايير القبول».
//! - `plan`: goal «الهدف»، phases «المراحل وبواباتها»، risks «المخاطر».
//! - `review`: summary «الخلاصة»، findings «الملاحظات».
//! - `free`: summary «خلاصة النقاش».

use crate::Engine;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use council_core::{
    Actor, Approval, IssueState, Outcome, Ruling, SectionId, Session, Severity, Target,
};
use council_llm::MicroUsd;
use council_store::{Event, Store, StoreError};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

const INDEX: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'";
const MAX_BODY: usize = 64 * 1024;

pub struct App {
    pub db: PathBuf,
    pub engine: Arc<Engine>,
    pub token: String,
}

#[derive(Clone, Default)]
struct RunInfo {
    running: bool,
    failures: Vec<String>,
    reasons: Vec<String>,
    questions: Vec<String>,
    budget_exhausted: bool,
    error: Option<String>,
}

struct Shared {
    db: PathBuf,
    engine: Arc<Engine>,
    token: String,
    port: u16,
    runs: Mutex<HashMap<String, RunInfo>>,
}

impl Shared {
    fn run_info(&self, id: &str) -> RunInfo {
        let runs = self.runs.lock().unwrap_or_else(|p| p.into_inner());
        runs.get(id).cloned().unwrap_or_default()
    }

    fn is_running(&self, id: &str) -> bool {
        self.run_info(id).running
    }

    fn set_run(&self, id: &str, info: RunInfo) {
        let mut runs = self.runs.lock().unwrap_or_else(|p| p.into_inner());
        runs.insert(id.to_string(), info);
    }

    fn begin_run(&self, id: &str) {
        self.set_run(
            id,
            RunInfo {
                running: true,
                ..RunInfo::default()
            },
        );
    }
}

/// رمز عشوائي من نظام التشغيل: 32 بايت بصيغة hex.
pub fn new_token() -> std::io::Result<String> {
    random_hex(32)
}

fn random_hex(bytes: usize) -> std::io::Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::getrandom(&mut buf).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

/// يرفض فورًا أي مستمع ليس على loopback.
pub async fn serve(app: App, listener: TcpListener) -> std::io::Result<()> {
    let addr = listener.local_addr()?;
    if !addr.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "listener must be loopback only",
        ));
    }
    let shared = Arc::new(Shared {
        db: app.db,
        engine: app.engine,
        token: app.token,
        port: addr.port(),
        runs: Mutex::new(HashMap::new()),
    });
    let router = Router::new()
        .route("/", get(index))
        .route("/app.js", get(app_js))
        .route("/style.css", get(style_css))
        .route("/api/sessions", get(list_sessions).post(create_session))
        .route("/api/sessions/{id}", get(get_session))
        .route("/api/sessions/{id}/say", post(say))
        .route("/api/sessions/{id}/continue", post(continue_round))
        .route("/api/sessions/{id}/issues", post(create_issue))
        .route("/api/sessions/{id}/issues/{n}/dismiss", post(dismiss_issue))
        .route("/api/sessions/{id}/issues/{n}/resolve", post(resolve_issue))
        .route("/api/sessions/{id}/approve", post(approve))
        .route("/api/sessions/{id}/export", get(export_session))
        .layer(middleware::from_fn_with_state(shared.clone(), guard))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .with_state(shared);
    axum::serve(listener, router).await
}

async fn guard(State(shared): State<Arc<Shared>>, req: Request, next: Next) -> Response {
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|host| {
            host == format!("127.0.0.1:{}", shared.port)
                || host == format!("localhost:{}", shared.port)
        });
    if !host_ok {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }
    let path = req.uri().path();
    if path == "/api" || path.starts_with("/api/") {
        let token_ok = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .is_some_and(|token| token == shared.token);
        if !token_ok {
            return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
        }
    }
    next.run(req).await
}

fn static_response(body: &'static str, content_type: &'static str, csp: bool) -> Response {
    let mut response = (StatusCode::OK, body).into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    if csp {
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        );
    }
    response
}

async fn index() -> Response {
    static_response(INDEX, "text/html; charset=utf-8", true)
}

async fn app_js() -> Response {
    static_response(APP_JS, "text/javascript; charset=utf-8", false)
}

async fn style_css() -> Response {
    static_response(STYLE_CSS, "text/css; charset=utf-8", false)
}

fn json_response(status: StatusCode, value: Value) -> Response {
    (status, Json(value)).into_response()
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, message.to_string()).into_response()
}

fn map_store_error(error: StoreError) -> Response {
    match error {
        StoreError::NotFound => error_response(StatusCode::NOT_FOUND, "الجلسة غير موجودة"),
        StoreError::Exists | StoreError::Rule(_) | StoreError::StepConflict => {
            error_response(StatusCode::CONFLICT, "تعارض مع حالة الجلسة")
        }
        StoreError::Corrupt(_) | StoreError::Db(_) => {
            error_response(StatusCode::INTERNAL_SERVER_ERROR, "خطأ داخلي")
        }
    }
}

fn open_store(shared: &Shared) -> Result<Store, Response> {
    Store::open(&shared.db).map_err(map_store_error)
}

fn load_session(shared: &Shared, id: &str) -> Result<(Store, Session), Response> {
    let store = open_store(shared)?;
    let session = store.load(id).map_err(map_store_error)?;
    Ok((store, session))
}

fn ensure_not_running(shared: &Shared, id: &str) -> Result<(), Response> {
    if shared.is_running(id) {
        return Err(error_response(
            StatusCode::CONFLICT,
            "المجلس يعمل على هذه الجلسة",
        ));
    }
    Ok(())
}

fn parse_body(body: Bytes) -> Result<Value, Response> {
    if body.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(&body)
        .map_err(|_| error_response(StatusCode::BAD_REQUEST, "جسم غير صالح"))
}

fn body_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn template_table() -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
    vec![
        (
            "consult",
            vec![
                ("context", "السياق"),
                ("options", "الخيارات"),
                ("recommendation", "التوصية"),
            ],
        ),
        (
            "spec",
            vec![
                ("goal", "الهدف"),
                ("requirements", "المتطلبات"),
                ("acceptance", "معايير القبول"),
            ],
        ),
        (
            "plan",
            vec![
                ("goal", "الهدف"),
                ("phases", "المراحل وبواباتها"),
                ("risks", "المخاطر"),
            ],
        ),
        (
            "review",
            vec![("summary", "الخلاصة"), ("findings", "الملاحظات")],
        ),
        ("free", vec![("summary", "خلاصة النقاش")]),
    ]
}

fn template_sections(name: &str) -> Option<Vec<(String, String)>> {
    template_table()
        .into_iter()
        .find(|(t, _)| *t == name)
        .map(|(_, sections)| {
            sections
                .into_iter()
                .map(|(id, title)| (id.to_string(), title.to_string()))
                .collect()
        })
}

fn ordered_sections(required: &BTreeSet<SectionId>) -> Vec<(String, String)> {
    let wanted: BTreeSet<String> = required.iter().map(|id| id.0.clone()).collect();
    for (_, sections) in template_table() {
        let ids: BTreeSet<String> = sections.iter().map(|(id, _)| id.to_string()).collect();
        if ids == wanted {
            return sections
                .into_iter()
                .map(|(id, title)| (id.to_string(), title.to_string()))
                .collect();
        }
    }
    wanted.into_iter().map(|id| (id.clone(), id)).collect()
}

fn said_messages(store: &Store, id: &str) -> Result<Vec<String>, Response> {
    let events = store.events(id).map_err(map_store_error)?;
    Ok(events
        .iter()
        .filter_map(|event| match event {
            Event::Said { text } => Some(text.clone()),
            _ => None,
        })
        .collect())
}

fn format_cost(micro: MicroUsd) -> String {
    let ten_thousandths = micro.0.saturating_add(50) / 100;
    format!(
        "{}.{:04}",
        ten_thousandths / 10_000,
        ten_thousandths % 10_000
    )
}

fn spawn_round(shared: Arc<Shared>, id: String) {
    shared.begin_run(&id);
    tokio::spawn(async move {
        let outcome = async {
            let mut store = Store::open(&shared.db).map_err(crate::EngineError::Store)?;
            shared.engine.run(&mut store, &id).await
        }
        .await;
        let info = match outcome {
            Ok(report) => RunInfo {
                running: false,
                failures: report.failures,
                reasons: report.reasons,
                questions: report.questions,
                budget_exhausted: report.budget_exhausted,
                error: None,
            },
            Err(_) => RunInfo {
                running: false,
                failures: Vec::new(),
                reasons: Vec::new(),
                questions: Vec::new(),
                budget_exhausted: false,
                error: Some("تعذّر إكمال الجولة.".to_string()),
            },
        };
        for reason in &info.reasons {
            eprintln!("{reason}");
        }
        shared.set_run(&id, info);
    });
}

fn parse_questions(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|rest| rest.trim_end().strip_suffix("```").unwrap_or(rest))
        .unwrap_or(trimmed);
    let Ok(value) = serde_json::from_str::<Value>(unfenced) else {
        return Vec::new();
    };
    let Some(items) = value.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(Value::as_str)
        .map(ToString::to_string)
        .collect()
}

fn stored_questions(store: &Store, id: &str, messages: &[String]) -> Vec<String> {
    let round = messages.len();
    let from_step = |step: &str| -> Vec<String> {
        match store.call(id, step) {
            Ok(Some(record)) => parse_questions(&record.response.text),
            _ => Vec::new(),
        }
    };
    let mut questions = from_step(&format!("r{round}.advise"));
    if questions.is_empty() {
        questions = from_step(&format!("r{round}.advise.retry"));
    }
    if questions.is_empty() {
        questions = from_step(&format!("r{round}.revise"));
    }
    if questions.is_empty() {
        questions = from_step(&format!("r{round}.revise.retry"));
    }
    questions
}

fn build_view(
    shared: &Shared,
    store: &Store,
    id: &str,
    session: &Session,
) -> Result<Value, Response> {
    let messages = said_messages(store, id)?;
    let run = shared.run_info(id);
    let mut questions = run.questions.clone();
    if questions.is_empty() {
        questions = stored_questions(store, id, &messages);
    }
    let sections: Vec<Value> = ordered_sections(session.required())
        .into_iter()
        .map(|(section_id, title)| {
            let section = session.sections().get(&SectionId(section_id.clone()));
            let (body, reviewed) = match section {
                Some(section) => (
                    section.body.clone(),
                    section.reviewed_revision == Some(section.revision),
                ),
                None => (String::new(), false),
            };
            json!({
                "id": section_id,
                "title": title,
                "body": body,
                "reviewed": reviewed,
            })
        })
        .collect();
    let issues: Vec<Value> = session
        .issues()
        .values()
        .map(|issue| {
            let by = match &issue.raised_by {
                Actor::Owner => "owner".to_string(),
                Actor::Member(member) => member.0.clone(),
            };
            let severity = match issue.severity {
                Severity::Fatal => "fatal",
                Severity::Major => "major",
                Severity::Minor => "minor",
            };
            let section = match &issue.target {
                Target::Section(section) => json!(section.0),
                Target::Document => Value::Null,
            };
            let state = match &issue.state {
                IssueState::Open => "open",
                IssueState::Resolved { .. } => "resolved",
                IssueState::DismissedByOwner => "dismissed",
            };
            json!({
                "id": issue.id,
                "by": by,
                "severity": severity,
                "section": section,
                "text": issue.text,
                "state": state,
            })
        })
        .collect();
    let approval = match session.approval() {
        None => "none",
        Some(Approval::Clean) => "clean",
        Some(Approval::WithOpenIssues(_)) => "with_open_issues",
    };
    let spent = store.spent(id).map_err(map_store_error)?;
    Ok(json!({
        "id": id,
        "running": run.running,
        "revision": session.revision(),
        "sections": sections,
        "issues": issues,
        "messages": messages,
        "questions": questions,
        "failures": run.failures,
        "reasons": run.reasons,
        "budget_exhausted": run.budget_exhausted,
        "error": run.error,
        "ready": session.readiness().is_ready(),
        "approval": approval,
        "cost_usd": format_cost(spent),
    }))
}

async fn list_sessions(State(shared): State<Arc<Shared>>) -> Response {
    let store = match open_store(&shared) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let ids = match store.sessions() {
        Ok(ids) => ids,
        Err(error) => return map_store_error(error),
    };
    let mut out = Vec::new();
    for id in ids {
        let title = match (store.load(&id), said_messages(&store, &id)) {
            (Ok(_), Ok(messages)) => messages.into_iter().next().unwrap_or_else(|| id.clone()),
            _ => id.clone(),
        };
        out.push(json!({ "id": id, "title": title }));
    }
    json_response(StatusCode::OK, Value::Array(out))
}

async fn create_session(State(shared): State<Arc<Shared>>, body: Bytes) -> Response {
    let value = match parse_body(body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let template = match body_str(&value, "template") {
        Some(template) => template.to_string(),
        None => return error_response(StatusCode::BAD_REQUEST, "القالب مفقود"),
    };
    let sections = match template_sections(&template) {
        Some(sections) => sections,
        None => return error_response(StatusCode::BAD_REQUEST, "القالب غير معروف"),
    };
    let question = match body_str(&value, "question") {
        Some(question) if !question.trim().is_empty() => question.to_string(),
        _ => return error_response(StatusCode::BAD_REQUEST, "السؤال فارغ"),
    };
    let required: Vec<SectionId> = sections
        .iter()
        .map(|(id, _)| SectionId(id.clone()))
        .collect();
    let mut store = match open_store(&shared) {
        Ok(store) => store,
        Err(response) => return response,
    };
    let mut last_error = None;
    for _ in 0..16 {
        let id = match random_hex(16) {
            Ok(id) => id,
            Err(error) => {
                return error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("تعذّر إنشاء معرّف: {error}"),
                )
            }
        };
        match store.create(&id, &required) {
            Ok(()) => {
                if let Err(error) = store.append(
                    &id,
                    &Event::Said {
                        text: question.clone(),
                    },
                ) {
                    return map_store_error(error);
                }
                spawn_round(shared.clone(), id.clone());
                return json_response(StatusCode::OK, json!({ "id": id }));
            }
            Err(StoreError::Exists) => continue,
            Err(error) => {
                last_error = Some(error);
                break;
            }
        }
    }
    match last_error {
        Some(error) => map_store_error(error),
        None => error_response(StatusCode::INTERNAL_SERVER_ERROR, "تعذّر إنشاء الجلسة"),
    }
}

async fn get_session(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    let (store, session) = match load_session(&shared, &id) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    match build_view(&shared, &store, &id, &session) {
        Ok(view) => json_response(StatusCode::OK, view),
        Err(response) => response,
    }
}

async fn say(State(shared): State<Arc<Shared>>, Path(id): Path<String>, body: Bytes) -> Response {
    let (mut store, _session) = match load_session(&shared, &id) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    if let Err(response) = ensure_not_running(&shared, &id) {
        return response;
    }
    let value = match parse_body(body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let text = match body_str(&value, "text") {
        Some(text) if !text.trim().is_empty() => text.to_string(),
        _ => return error_response(StatusCode::BAD_REQUEST, "النص فارغ"),
    };
    if let Err(error) = store.append(&id, &Event::Said { text }) {
        return map_store_error(error);
    }
    spawn_round(shared.clone(), id);
    StatusCode::ACCEPTED.into_response()
}

async fn continue_round(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    if let Err(response) = load_session(&shared, &id) {
        return response;
    }
    if let Err(response) = ensure_not_running(&shared, &id) {
        return response;
    }
    spawn_round(shared.clone(), id);
    StatusCode::ACCEPTED.into_response()
}

async fn create_issue(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let (mut store, session) = match load_session(&shared, &id) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    if let Err(response) = ensure_not_running(&shared, &id) {
        return response;
    }
    let value = match parse_body(body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let severity = match body_str(&value, "severity") {
        Some("fatal") => Severity::Fatal,
        Some("major") => Severity::Major,
        Some("minor") => Severity::Minor,
        _ => return error_response(StatusCode::BAD_REQUEST, "الخطورة غير معروفة"),
    };
    let text = match body_str(&value, "text") {
        Some(text) if !text.trim().is_empty() => text.to_string(),
        _ => return error_response(StatusCode::BAD_REQUEST, "النص فارغ"),
    };
    let target = match value.get("section") {
        None | Some(Value::Null) => Target::Document,
        Some(Value::String(section)) => {
            let section_id = SectionId(section.clone());
            if session.sections().contains_key(&section_id) {
                Target::Section(section_id)
            } else if session.required().contains(&section_id) {
                Target::Document
            } else {
                return error_response(StatusCode::BAD_REQUEST, "القسم غير معروف");
            }
        }
        Some(_) => return error_response(StatusCode::BAD_REQUEST, "القسم غير صالح"),
    };
    if let Err(error) = store.append(
        &id,
        &Event::IssueRaised {
            by: Actor::Owner,
            target,
            severity,
            text,
        },
    ) {
        return map_store_error(error);
    }
    json_response(StatusCode::OK, json!({}))
}

async fn dismiss_issue(
    State(shared): State<Arc<Shared>>,
    Path((id, issue)): Path<(String, u32)>,
) -> Response {
    let (mut store, _session) = match load_session(&shared, &id) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    if let Err(response) = ensure_not_running(&shared, &id) {
        return response;
    }
    if let Err(error) = store.append(&id, &Event::Dismissed { issue }) {
        return map_store_error(error);
    }
    json_response(StatusCode::OK, json!({}))
}

async fn resolve_issue(
    State(shared): State<Arc<Shared>>,
    Path((id, issue)): Path<(String, u32)>,
    body: Bytes,
) -> Response {
    let (mut store, session) = match load_session(&shared, &id) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    if let Err(response) = ensure_not_running(&shared, &id) {
        return response;
    }
    let value = match parse_body(body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let section_name = match body_str(&value, "section") {
        Some(section) if !section.trim().is_empty() => section.to_string(),
        _ => return error_response(StatusCode::BAD_REQUEST, "القسم مفقود"),
    };
    let section_id = SectionId(section_name);
    let revision = match session.sections().get(&section_id) {
        Some(section) => section.revision,
        None => return error_response(StatusCode::BAD_REQUEST, "القسم غير موجود بعد"),
    };
    let ruling = Ruling {
        by: Actor::Owner,
        section: section_id,
        revision,
        outcome: Outcome::Resolved,
    };
    if let Err(error) = store.append(&id, &Event::Ruled { issue, ruling }) {
        return map_store_error(error);
    }
    json_response(StatusCode::OK, json!({}))
}

async fn approve(
    State(shared): State<Arc<Shared>>,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    let (mut store, _session) = match load_session(&shared, &id) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    if let Err(response) = ensure_not_running(&shared, &id) {
        return response;
    }
    let value = match parse_body(body) {
        Ok(value) => value,
        Err(response) => return response,
    };
    let seen = match value
        .get("revision")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
    {
        Some(seen) => seen,
        None => return error_response(StatusCode::BAD_REQUEST, "رقم النسخة مفقود"),
    };
    if let Err(error) = store.append(&id, &Event::Approved { seen }) {
        return map_store_error(error);
    }
    json_response(StatusCode::OK, json!({}))
}

fn build_export(
    shared: &Shared,
    id: &str,
    session: &Session,
    store: &Store,
) -> Result<String, Response> {
    let _ = shared;
    let messages = said_messages(store, id)?;
    let title = messages.first().cloned().unwrap_or_else(|| id.to_string());
    let mut out = format!("# {title}\n");
    for (section_id, section_title) in ordered_sections(session.required()) {
        if let Some(section) = session.sections().get(&SectionId(section_id)) {
            out.push_str(&format!(
                "\n## {section_title}\n\n{}\n",
                section.body.trim_end()
            ));
        }
    }
    out.push_str("\n## الخلافات\n");
    let disputes = session.disputes();
    if disputes.is_empty() {
        out.push_str("\nلا خلافات.\n");
    } else {
        for issue_id in &disputes {
            if let Some(issue) = session.issues().get(issue_id) {
                let by = match &issue.raised_by {
                    Actor::Owner => "owner".to_string(),
                    Actor::Member(member) => member.0.clone(),
                };
                let severity = match issue.severity {
                    Severity::Fatal => "fatal",
                    Severity::Major => "major",
                    Severity::Minor => "minor",
                };
                out.push_str(&format!(
                    "\n- [{}] {} (بقلم {}، خطورة {})\n",
                    issue_id, issue.text, by, severity
                ));
            }
        }
    }
    let approval = match session.approval() {
        None => "بلا اعتماد (none)",
        Some(Approval::Clean) => "معتمد (clean)",
        Some(Approval::WithOpenIssues(_)) => "معتمد مع خلافات مفتوحة (with_open_issues)",
    };
    out.push_str(&format!("\n## الاعتماد\n\n{approval}\n"));
    Ok(out)
}

async fn export_session(State(shared): State<Arc<Shared>>, Path(id): Path<String>) -> Response {
    let (store, session) = match load_session(&shared, &id) {
        Ok(pair) => pair,
        Err(response) => return response,
    };
    match build_export(&shared, &id, &session, &store) {
        Ok(markdown) => {
            let mut response = (StatusCode::OK, markdown).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/markdown; charset=utf-8"),
            );
            response
        }
        Err(response) => response,
    }
}
