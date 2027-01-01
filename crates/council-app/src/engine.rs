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
//!
//! توضيح T07: إن تعذّر مزوّد خطوة (خطأ لا رد محفوظ له) فلا تُنفَّذ `rule` في هذا التشغيل؛
//! تُكمل الجولة لاحقًا بترتيبها. أما JSON الفاسد مرتين فنهائي للجولة، ويتابع الحَكَم.
//!
//! توضيحات ملزمة (T06ب):
//! - كل عضو، في كل جولة، يرى سؤال المالك الأول، ويرى تعقيبه الأخير إن وُجد.
//! - كلام الأعضاء (ومنه ردود المؤلف) لا يصل الحَكَم إلا داخل الغلاف؛ لا ردود خام.
//! - اعتراض على قسم غير موجود في الجلسة (ولو كان مطلوبًا) اعتراض على الوثيقة.
//! - الناقد يُثبّت مراجعة الأقسام في quick فقط؛ وفي balanced المراجعة للحَكَم.
//! - الحقول الأساسية لازمة: `sections`، و`issues`، و`rulings` و`reviewed`. `{}` ليس ردًا.

use council_core::{
    Actor, IssueId, IssueState, MemberId, Outcome, Readiness, RuleError, Ruling, SectionId,
    Session, Severity, Target,
};
use council_llm::{with_retry, MicroUsd, Provider, Request};
use council_store::{CallRecord, Event, Store, StoreError};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crate::{Config, Depth, Member, Role};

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
    /// سبب كل فشل بالترتيب نفسه: "member: reason". المفتاح محذوف منه في المزوّد.
    pub reasons: Vec<String>,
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
    advisor: Member,
    critic: Member,
    ruler: Option<Member>,
}

impl Engine {
    /// مستشار واحد وناقد واحد، وحَكَم واحد في balanced، ومزوّد لكل عضو؛ وإلا `Setup`.
    pub fn new(
        config: Config,
        providers: BTreeMap<String, Arc<dyn Provider>>,
    ) -> Result<Self, EngineError> {
        fn setup(message: &str) -> EngineError {
            EngineError::Setup(message.into())
        }
        fn exactly_one(config: &Config, role: Role, what: &str) -> Result<Member, EngineError> {
            let mut found = config.members.iter().filter(|member| member.role == role);
            let member = found
                .next()
                .ok_or_else(|| EngineError::Setup(format!("missing {what}")))?
                .clone();
            if found.next().is_some() {
                return Err(EngineError::Setup(format!("more than one {what}")));
            }
            Ok(member)
        }
        let advisor = exactly_one(&config, Role::Advisor, "advisor")?;
        let critic = exactly_one(&config, Role::Critic, "critic")?;
        let ruler = match config.depth {
            Depth::Balanced => Some(exactly_one(&config, Role::Ruler, "ruler")?),
            Depth::Quick => {
                let mut rulers = config
                    .members
                    .iter()
                    .filter(|member| member.role == Role::Ruler);
                let first = rulers.next().cloned();
                if rulers.next().is_some() {
                    return Err(setup("more than one ruler"));
                }
                first
            }
        };
        for member in &config.members {
            if !providers.contains_key(&member.id) {
                return Err(setup("missing provider for a member"));
            }
        }
        Ok(Self {
            config,
            providers,
            retry_delay: Duration::from_secs(1),
            advisor,
            critic,
            ruler,
        })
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
        let events = store.events(session_id)?;
        let saids: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                Event::Said { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let Some(latest) = saids.last().copied() else {
            return Err(EngineError::NoQuestion);
        };
        let round = saids.len() as u32;
        let done_step = format!("r{round}.done");
        if store.step_done(session_id, &done_step)? {
            return finished_report(store, session_id, round);
        }
        let latest = latest.to_string();
        let first = saids[0].to_string();
        let mut owner_block = format!("Owner's first question:\n{first}\n");
        if saids.len() > 1 {
            owner_block.push_str(&format!("Owner's latest follow-up:\n{latest}\n"));
        }
        let mut failures: Vec<String> = Vec::new();
        let mut reasons: Vec<String> = Vec::new();
        let mut questions: Vec<String> = Vec::new();
        let mut budget_exhausted = false;
        let mut provider_failed = false;

        let advise_step = format!("r{round}.advise");
        let mut advise_ok = false;
        {
            let session = store.load(session_id)?;
            let req = advice_request(&session, &self.advisor, &owner_block);
            let valid = |text: &str| parse_advice(text, &session).map(|_| ());
            match self
                .step_response(store, session_id, &self.advisor, &advise_step, &req, valid)
                .await?
            {
                StepEnd::Budget => budget_exhausted = true,
                StepEnd::ProviderFailed(why) => {
                    failures.push(self.advisor.id.clone());
                    reasons.push(format!("{}: {why}", self.advisor.id));
                    provider_failed = true;
                }
                StepEnd::InvalidFailed(why) => {
                    failures.push(self.advisor.id.clone());
                    reasons.push(format!("{}: {why}", self.advisor.id));
                }
                StepEnd::Answered(text) => {
                    if let Ok(reply) = parse_advice(&text, &session) {
                        questions = reply.questions;
                        let by = Actor::Member(MemberId(self.advisor.id.clone()));
                        let step_events: Vec<Event> = reply
                            .sections
                            .iter()
                            .map(|(id, body)| Event::SectionEdited {
                                section: SectionId(id.clone()),
                                body: body.clone(),
                                by: by.clone(),
                            })
                            .collect();
                        commit_filtered(store, session_id, &advise_step, step_events)?;
                        advise_ok = true;
                    }
                }
            }
        }

        let critique_step = format!("r{round}.critique");
        if advise_ok && !budget_exhausted {
            let session = store.load(session_id)?;
            let req = critique_request(&session, &self.critic, &owner_block);
            let valid = |text: &str| parse_critique(text, &session).map(|_| ());
            match self
                .step_response(store, session_id, &self.critic, &critique_step, &req, valid)
                .await?
            {
                StepEnd::Budget => budget_exhausted = true,
                StepEnd::ProviderFailed(why) => {
                    failures.push(self.critic.id.clone());
                    reasons.push(format!("{}: {why}", self.critic.id));
                    provider_failed = true;
                }
                StepEnd::InvalidFailed(why) => {
                    failures.push(self.critic.id.clone());
                    reasons.push(format!("{}: {why}", self.critic.id));
                }
                StepEnd::Answered(text) => {
                    if let Ok(issues) = parse_critique(&text, &session) {
                        let by = Actor::Member(MemberId(self.critic.id.clone()));
                        let mut step_events: Vec<Event> = Vec::new();
                        let mut objected: BTreeSet<SectionId> = BTreeSet::new();
                        for issue in &issues {
                            if let Target::Section(id) = &issue.target {
                                objected.insert(id.clone());
                            }
                            step_events.push(Event::IssueRaised {
                                by: by.clone(),
                                target: issue.target.clone(),
                                severity: issue.severity,
                                text: issue.text.clone(),
                            });
                        }
                        if self.config.depth == Depth::Quick {
                            for section in session.sections().values() {
                                if !objected.contains(&section.id) {
                                    step_events.push(Event::Reviewed {
                                        section: section.id.clone(),
                                        revision: section.revision,
                                        by: by.clone(),
                                    });
                                }
                            }
                        }
                        commit_filtered(store, session_id, &critique_step, step_events)?;
                    }
                }
            }
        }

        let revise_step = format!("r{round}.revise");
        if !budget_exhausted {
            let session = store.load(session_id)?;
            let serious_open = session
                .issues()
                .values()
                .any(|issue| issue.state == IssueState::Open && issue.severity != Severity::Minor);
            if serious_open {
                let req = advice_request(&session, &self.advisor, &owner_block);
                let valid = |text: &str| parse_advice(text, &session).map(|_| ());
                match self
                    .step_response(store, session_id, &self.advisor, &revise_step, &req, valid)
                    .await?
                {
                    StepEnd::Budget => budget_exhausted = true,
                    StepEnd::ProviderFailed(why) => {
                        failures.push(self.advisor.id.clone());
                        reasons.push(format!("{}: {why}", self.advisor.id));
                        provider_failed = true;
                    }
                    StepEnd::InvalidFailed(why) => {
                        failures.push(self.advisor.id.clone());
                        reasons.push(format!("{}: {why}", self.advisor.id));
                    }
                    StepEnd::Answered(text) => {
                        if let Ok(reply) = parse_advice(&text, &session) {
                            if questions.is_empty() {
                                questions = reply.questions;
                            }
                            let by = Actor::Member(MemberId(self.advisor.id.clone()));
                            let step_events: Vec<Event> = reply
                                .sections
                                .iter()
                                .map(|(id, body)| Event::SectionEdited {
                                    section: SectionId(id.clone()),
                                    body: body.clone(),
                                    by: by.clone(),
                                })
                                .collect();
                            commit_filtered(store, session_id, &revise_step, step_events)?;
                        }
                    }
                }
            }
        }

        let rule_step = format!("r{round}.rule");
        if !budget_exhausted && !provider_failed && self.config.depth == Depth::Balanced {
            if let Some(ruler) = &self.ruler {
                let session = store.load(session_id)?;
                let any_open = session
                    .issues()
                    .values()
                    .any(|issue| issue.state == IssueState::Open);
                let any_unreviewed = !session.readiness().unreviewed.is_empty();
                if any_open || any_unreviewed {
                    let req =
                        rule_request(store, session_id, &session, ruler, round, &owner_block)?;
                    let valid = |text: &str| parse_ruling(text).map(|_| ());
                    match self
                        .step_response(store, session_id, ruler, &rule_step, &req, valid)
                        .await?
                    {
                        StepEnd::Budget => budget_exhausted = true,
                        StepEnd::ProviderFailed(why) | StepEnd::InvalidFailed(why) => {
                            failures.push(ruler.id.clone());
                            reasons.push(format!("{}: {why}", ruler.id));
                        }
                        StepEnd::Answered(text) => {
                            if let Ok(reply) = parse_ruling(&text) {
                                commit_rulings(store, session_id, &rule_step, ruler, &reply)?;
                            }
                        }
                    }
                }
            }
        }

        if failures.is_empty() && !budget_exhausted {
            store.commit_step(session_id, &done_step, &[])?;
        }
        let session = store.load(session_id)?;
        Ok(RoundReport {
            round,
            questions,
            failures,
            reasons,
            budget_exhausted,
            readiness: session.readiness(),
            disputes: session.disputes(),
            cost: store.spent(session_id)?,
        })
    }

    async fn step_response<F>(
        &self,
        store: &mut Store,
        session_id: &str,
        member: &Member,
        step: &str,
        req: &Request,
        valid: F,
    ) -> Result<StepEnd, EngineError>
    where
        F: Fn(&str) -> Result<(), ()>,
    {
        match self.pay(store, session_id, member, step, req).await? {
            Pay::Budget => Ok(StepEnd::Budget),
            Pay::Failed(why) => Ok(StepEnd::ProviderFailed(why)),
            Pay::Recorded(text) => {
                if valid(&text).is_ok() {
                    return Ok(StepEnd::Answered(text));
                }
                let retry_step = format!("{step}.retry");
                match self
                    .pay(store, session_id, member, &retry_step, req)
                    .await?
                {
                    Pay::Budget => Ok(StepEnd::Budget),
                    Pay::Failed(why) => Ok(StepEnd::ProviderFailed(why)),
                    Pay::Recorded(text) => {
                        if valid(&text).is_ok() {
                            Ok(StepEnd::Answered(text))
                        } else {
                            Ok(StepEnd::InvalidFailed(format!(
                                "الرد ليس بالصيغة المطلوبة (مرتين). أوله: {}",
                                text.chars().take(200).collect::<String>()
                            )))
                        }
                    }
                }
            }
        }
    }

    async fn pay(
        &self,
        store: &mut Store,
        session_id: &str,
        member: &Member,
        step: &str,
        req: &Request,
    ) -> Result<Pay, EngineError> {
        if let Some(record) = store.call(session_id, step)? {
            return Ok(Pay::Recorded(record.response.text));
        }
        let provider = self
            .providers
            .get(&member.id)
            .ok_or_else(|| EngineError::Setup("missing provider".into()))?;
        let spent = store.spent(session_id)?;
        let estimated_in = (req.system.len() + req.user.len()) as u64;
        let estimate = member
            .price()
            .cost(estimated_in, u64::from(member.max_output_tokens));
        if spent.0.saturating_add(estimate.0) > self.config.max_cost.0 {
            return Ok(Pay::Budget);
        }
        match with_retry(&**provider, req, 3, self.retry_delay).await {
            Ok(response) => {
                let cost = member.price().cost(response.tokens_in, response.tokens_out);
                let record = CallRecord {
                    request_key: req.key(),
                    response: response.clone(),
                    cost,
                };
                store.record_call(session_id, step, &record)?;
                Ok(Pay::Recorded(response.text))
            }
            Err(error) => Ok(Pay::Failed(error.to_string())),
        }
    }
}

enum StepEnd {
    Answered(String),
    /// تعذّر المزوّد ولا رد محفوظ للخطوة: الجولة تُكمل لاحقًا بترتيبها (R27).
    ProviderFailed(String),
    /// JSON فاسد مرتين: نهائي لهذه الجولة، والحَكَم يتابع.
    InvalidFailed(String),
    Budget,
}

enum Pay {
    Recorded(String),
    Failed(String),
    Budget,
}

fn finished_report(
    store: &Store,
    session_id: &str,
    round: u32,
) -> Result<RoundReport, EngineError> {
    let session = store.load(session_id)?;
    let mut questions = Vec::new();
    for step in [format!("r{round}.advise"), format!("r{round}.advise.retry")] {
        if let Some(record) = store.call(session_id, &step)? {
            if let Ok(reply) = parse_advice(&record.response.text, &session) {
                questions = reply.questions;
                break;
            }
        }
    }
    Ok(RoundReport {
        round,
        questions,
        failures: Vec::new(),
        reasons: Vec::new(),
        budget_exhausted: false,
        readiness: session.readiness(),
        disputes: session.disputes(),
        cost: store.spent(session_id)?,
    })
}

fn commit_filtered(
    store: &mut Store,
    session_id: &str,
    step: &str,
    events: Vec<Event>,
) -> Result<(), EngineError> {
    let mut working = store.load(session_id)?;
    let mut accepted: Vec<Event> = Vec::new();
    for event in events {
        accept(&mut working, &mut accepted, event);
    }
    store.commit_step(session_id, step, &accepted)?;
    Ok(())
}

fn commit_rulings(
    store: &mut Store,
    session_id: &str,
    step: &str,
    ruler: &Member,
    reply: &RulerReply,
) -> Result<(), EngineError> {
    let mut working = store.load(session_id)?;
    let mut accepted: Vec<Event> = Vec::new();
    let by = Actor::Member(MemberId(ruler.id.clone()));
    for ruling in &reply.rulings {
        let Some(revision) = working
            .sections()
            .get(&ruling.section)
            .map(|section| section.revision)
        else {
            continue;
        };
        let event = Event::Ruled {
            issue: ruling.issue,
            ruling: Ruling {
                by: by.clone(),
                section: ruling.section.clone(),
                revision,
                outcome: ruling.outcome,
            },
        };
        accept(&mut working, &mut accepted, event);
    }
    for section_id in &reply.reviewed {
        let Some(revision) = working
            .sections()
            .get(section_id)
            .map(|section| section.revision)
        else {
            continue;
        };
        let event = Event::Reviewed {
            section: section_id.clone(),
            revision,
            by: by.clone(),
        };
        accept(&mut working, &mut accepted, event);
    }
    store.commit_step(session_id, step, &accepted)?;
    Ok(())
}

fn accept(working: &mut Session, accepted: &mut Vec<Event>, event: Event) {
    let mut trial = working.clone();
    if apply(&mut trial, &event).is_ok() {
        *working = trial;
        accepted.push(event);
    }
}

fn apply(session: &mut Session, event: &Event) -> Result<(), RuleError> {
    match event {
        Event::SectionEdited { section, body, by } => {
            session.edit_section(section.clone(), body, by.clone());
            Ok(())
        }
        Event::IssueRaised {
            by,
            target,
            severity,
            text,
        } => session
            .raise(by.clone(), target.clone(), *severity, text)
            .map(|_| ()),
        Event::Ruled { issue, ruling } => session.rule(*issue, ruling.clone()),
        Event::Dismissed { issue } => session.owner_dismiss(*issue),
        Event::Reviewed {
            section,
            revision,
            by,
        } => session.record_review(section, *revision, by.clone()),
        Event::Approved { seen } => session.approve(*seen).map(|_| ()),
        Event::Said { .. } => Ok(()),
    }
}

fn system_prompt(member: &Member, role_line: &str) -> String {
    let mut prompt = format!(
        "You are a member of a decision council. {role_line} Reply with JSON only, no other text."
    );
    if let Some(persona) = &member.persona {
        prompt.push_str(&format!("\nPersona: {persona}"));
    }
    prompt.push_str("\nWrite all content in the language of the owner's latest message.");
    prompt
}

fn advice_request(session: &Session, member: &Member, owner_block: &str) -> Request {
    let required: Vec<&str> = session.required().iter().map(|id| id.0.as_str()).collect();
    Request {
        model: member.model.clone(),
        system: system_prompt(
            member,
            "You advise the owner and write or revise the document.",
        ),
        user: format!(
            "{owner_block}{}\n{}\nReply with JSON only with keys: sections (object from section id to body), replies (list of issue and text), questions (list of strings). Use only these sections: {}. Each section at most 8000 characters; at most 3 questions.",
            document_block(session),
            open_issues_block(session),
            required.join(", "),
        ),
        max_output_tokens: member.max_output_tokens,
    }
}

fn critique_request(session: &Session, member: &Member, owner_block: &str) -> Request {
    Request {
        model: member.model.clone(),
        system: system_prompt(member, "You criticise the document and raise issues."),
        user: format!(
            "{owner_block}Document:\n{}\n{}\nReply with JSON only with key: issues (list of section, severity fatal|major|minor, and text; section may be null). At most 10 issues.",
            document_block(session),
            open_issues_block(session),
        ),
        max_output_tokens: member.max_output_tokens,
    }
}

fn rule_request(
    store: &Store,
    session_id: &str,
    session: &Session,
    ruler: &Member,
    round: u32,
    owner_block: &str,
) -> Result<Request, EngineError> {
    let mut recorded = String::new();
    for step in [
        format!("r{round}.advise"),
        format!("r{round}.advise.retry"),
        format!("r{round}.revise"),
        format!("r{round}.revise.retry"),
    ] {
        if let Some(record) = store.call(session_id, &step)? {
            recorded.push_str(&wrap(&record.response.text));
            recorded.push('\n');
        }
    }
    Ok(Request {
        model: ruler.model.clone(),
        system: system_prompt(ruler, "You rule on open issues and review sections."),
        user: format!(
            "{owner_block}Document:\n{}\n{}\nRecorded member responses this round:\n{recorded}\nReply with JSON only with keys: rulings (list of issue, section, outcome resolved|upheld) and reviewed (list of section ids).",
            document_block(session),
            open_issues_block(session),
        ),
        max_output_tokens: ruler.max_output_tokens,
    })
}

fn document_block(session: &Session) -> String {
    let mut out = String::new();
    for section in session.sections().values() {
        out.push_str(&format!("[{}]\n{}\n", section.id.0, wrap(&section.body)));
    }
    out
}

fn open_issues_block(session: &Session) -> String {
    let mut out = String::new();
    for issue in session
        .issues()
        .values()
        .filter(|issue| issue.state == IssueState::Open)
    {
        let target = match &issue.target {
            Target::Section(id) => id.0.clone(),
            Target::Document => "document".to_string(),
        };
        let text = match &issue.raised_by {
            Actor::Member(_) => wrap(&issue.text),
            Actor::Owner => issue.text.clone(),
        };
        out.push_str(&format!(
            "- #{} ({:?}, {}): {}\n",
            issue.id, issue.severity, target, text
        ));
    }
    out
}

fn wrap(text: &str) -> String {
    format!("<<<DATA\n{}\n<<<END>>>", text.replace("<<<", "<< <"))
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdviceWire {
    sections: BTreeMap<String, String>,
    #[serde(default)]
    replies: Vec<ReplyWire>,
    #[serde(default)]
    questions: Vec<String>,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReplyWire {
    issue: IssueId,
    text: String,
}

struct ParsedIssue {
    target: Target,
    severity: Severity,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CritiqueWire {
    issues: Vec<IssueWire>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IssueWire {
    #[serde(default)]
    section: Option<String>,
    severity: String,
    text: String,
}

struct RulerReply {
    rulings: Vec<ParsedRuling>,
    reviewed: Vec<SectionId>,
}

struct ParsedRuling {
    issue: IssueId,
    section: SectionId,
    outcome: Outcome,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulerWire {
    rulings: Vec<RulingWire>,
    reviewed: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulingWire {
    issue: IssueId,
    section: String,
    outcome: String,
}

fn unfence(text: &str) -> &str {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let rest = rest.strip_suffix("```").unwrap_or(rest).trim();
    match rest.find('{') {
        Some(start) => &rest[start..],
        None => rest,
    }
}

fn parse_advice(text: &str, session: &Session) -> Result<AdviceWire, ()> {
    let wire: AdviceWire = serde_json::from_str(unfence(text)).map_err(|_| ())?;
    if wire.questions.len() > 3 {
        return Err(());
    }
    for (id, body) in &wire.sections {
        if !session.required().contains(&SectionId(id.clone())) {
            return Err(());
        }
        if body.chars().count() > 8000 {
            return Err(());
        }
    }
    Ok(wire)
}

fn parse_critique(text: &str, session: &Session) -> Result<Vec<ParsedIssue>, ()> {
    let wire: CritiqueWire = serde_json::from_str(unfence(text)).map_err(|_| ())?;
    if wire.issues.len() > 10 {
        return Err(());
    }
    let mut issues = Vec::new();
    for issue in wire.issues {
        let severity = match issue.severity.as_str() {
            "fatal" => Severity::Fatal,
            "major" => Severity::Major,
            "minor" => Severity::Minor,
            _ => return Err(()),
        };
        let target = match &issue.section {
            Some(id) if session.sections().contains_key(&SectionId(id.clone())) => {
                Target::Section(SectionId(id.clone()))
            }
            _ => Target::Document,
        };
        issues.push(ParsedIssue {
            target,
            severity,
            text: issue.text,
        });
    }
    Ok(issues)
}

fn parse_ruling(text: &str) -> Result<RulerReply, ()> {
    let wire: RulerWire = serde_json::from_str(unfence(text)).map_err(|_| ())?;
    let mut rulings = Vec::new();
    for ruling in wire.rulings {
        let outcome = match ruling.outcome.as_str() {
            "resolved" => Outcome::Resolved,
            "upheld" => Outcome::Upheld,
            _ => return Err(()),
        };
        rulings.push(ParsedRuling {
            issue: ruling.issue,
            section: SectionId(ruling.section),
            outcome,
        });
    }
    Ok(RulerReply {
        rulings,
        reviewed: wire.reviewed.into_iter().map(SectionId).collect(),
    })
}
