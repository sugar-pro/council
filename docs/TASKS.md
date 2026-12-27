# بطاقات المهام

مهمة واحدة في كل مرة، ولا تبدأ التالية قبل قبول المراجع.

| المهمة | العمل | القبول |
|---|---|---|
| **T01** | دوال الإغلاق في council-core: `new`, `edit_section`, `raise`, `rule`, `owner_dismiss`, `disputes` | `council-core acceptance_t01` |
| **T02** | `record_review`, `readiness`, `approve`، ثم احذف `#![allow]` من core | `council-core acceptance_t02` |
| **T03** | council-llm كاملًا، ثم احذف `#![allow]` منه | `council-llm acceptance_t03` |
| **T04** | council-store: أجسام دوال `Store`، ثم احذف `#![allow]` منه | `council-store acceptance_t04` |
| **T05** | `OpenAiCompatible` في council-llm، و`parse_config` في council-app، وإصلاح كلفة store الفاسدة | `acceptance_t05` في الحزم الثلاث |
| **T06** | `commit_step` و`step_done` و`user_version` في store، ثم `Engine` في council-app | `acceptance_t06` في app وstore وllm |
| T07 | سطر أوامر وصفحة محلية عربية (RTL): محادثة، وثيقة، اعتراضات بأزرار | كذلك |
| T08 | تجربة استعمال حقيقية: سؤال من أسئلة المالك المعلقة حتى القرار | المالك يحكم |

## ملاحظات على T01–T03
- اقرأ الاختبارات أولًا؛ هي تعريف السلوك.
- `rule`: تحقق من كل الأخطاء قبل تغيير أي حالة.
- `edit_section`: النص المطابق لا يغيّر شيئًا، ولا يضيف مؤلفًا.
- `Recorded`: لا تسجّل الأخطاء، واكتب الملف بطريقة لا تترك نصف ملف.

## ملاحظات على T04
- ابدأ بتطبيق حزمة المراجع (التزامها جاهز)، ولا تعدّل ما فيها من ملفات محمية.
- أعد بناء الجلسة بدوال core وحدها. لا تكرر أي قاعدة داخل store.
- `append`: معاملة `IMMEDIATE` تقرأ وتتحقق وتُدرج معًا، مع `busy_timeout`.
- الجداول: `sessions` و`events` و`calls`، وtriggers تمنع UPDATE وDELETE عليها.
- لا `unwrap` على ما يُقرأ من القاعدة؛ البيانات الفاسدة `Corrupt`.

## ملاحظات على T05
- المسارات الثلاثة: `council-llm acceptance_t05` و`council-app acceptance_t05` و`council-store acceptance_t05`. أضفها كلها إلى done.txt.
- لا اعتماديات جديدة غير ما في الحزمة (`reqwest` و`toml`). لا مفاتيح حقيقية ولا استدعاء لمزوّد حقيقي.
- الأخطاء: 429 و408 و5xx والشبكة `Transient`، وغيرها `Permanent`. احذف المفتاح من النص قبل تقصيره.
- `content` فارغ أو null مع 200 ليس خطأ: نص فارغ مع رموزه.
- في store: لا `as` بين `i64` و`u64`؛ ما خرج عن المدى خطأ.

## ملاحظات على T06
- ابدأ بـ store (خطوة صغيرة)، ثم المحرك. وصف البروتوكول كله في أعلى `crates/council-app/src/engine.rs`.
- إصلاحان من مراجعة T05: `api_key_env` أحرف كبيرة وأرقام و`_` فقط (لأن مفاتيح مثل `gsk_…` كانت تُقبل، وهذا نقص في اختبار المراجع)، و`no_proxy` للعناوين المحلية وحدها.
- لا تكرر قواعد core في المحرك: جرّب الأحداث على نسخة من `Session` وأسقط المرفوض، ثم `commit_step`.
- لا مفاتيح ولا استدعاء حقيقي. لا اعتماديات جديدة غير ما في الحزمة.
- اكتب التعليمات (system prompts) بالإنجليزية، واطلب كتابة المحتوى بلغة سؤال المالك.
