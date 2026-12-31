//! الخادم المحلي وواجهته. التواقيع ومسارات HTTP وأشكال JSON عقدٌ يملكه المراجع.
//!
//! الأمان: الاستماع على loopback فقط؛ `Host` يجب أن يكون `127.0.0.1:<port>` أو `localhost:<port>` وإلا 403؛
//! كل `/api/*` يتطلب `Authorization: Bearer <token>` وإلا 401؛ لا CORS؛ الجسم ≤ 64 KiB (413)؛
//! والصفحة تُقدَّم مع `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'`.
//! الرمز يصل الصفحة في جزء العنوان `#token=…` ولا يُكتب في أي ملف.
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
//!   "messages":[..],"questions":[..],"failures":[..],"budget_exhausted":bool,"error":string|null,
//!   "ready":bool,"approval":"none|clean|with_open_issues","cost_usd":"0.0720"}`
//! حيث `by` = "owner" أو معرّف العضو، و`cost_usd` بأربع خانات عشرية.
//!
//! القوالب (معرّف القسم: عنوانه):
//! - `consult`: context «السياق»، options «الخيارات»، recommendation «التوصية».
//! - `spec`: goal «الهدف»، requirements «المتطلبات»، acceptance «معايير القبول».
//! - `plan`: goal «الهدف»، phases «المراحل وبواباتها»، risks «المخاطر».
//! - `review`: summary «الخلاصة»، findings «الملاحظات».
//! - `free`: summary «خلاصة النقاش».

// مؤقت: احذف السطر التالي عند إتمام T07.
#![allow(unused_variables, unused_imports, dead_code)]

use crate::Engine;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::net::TcpListener;

pub struct App {
    pub db: PathBuf,
    pub engine: Arc<Engine>,
    pub token: String,
}

/// رمز عشوائي من نظام التشغيل: 32 بايت بصيغة hex.
pub fn new_token() -> std::io::Result<String> {
    todo!()
}

/// يرفض فورًا أي مستمع ليس على loopback.
pub async fn serve(app: App, listener: TcpListener) -> std::io::Result<()> {
    todo!()
}
