//! تخزين الجلسات: سجل أحداث في SQLite، إضافة فقط.
//! التواقيع والأنواع العامة وأسماء الجداول (`events`, `calls`) عقدٌ يملكه المراجع.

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
    /// كلام المالك: سؤاله ثم تعقيباته. لا يغيّر الجلسة.
    Said {
        text: String,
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

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    required TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS events (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES sessions(id),
    body TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS calls (
    session_id TEXT NOT NULL REFERENCES sessions(id),
    step TEXT NOT NULL,
    request_key TEXT NOT NULL,
    response TEXT NOT NULL,
    cost INTEGER NOT NULL,
    PRIMARY KEY (session_id, step)
);
CREATE TRIGGER IF NOT EXISTS events_no_update
BEFORE UPDATE ON events BEGIN
    SELECT RAISE(ABORT, 'events are append-only');
END;
CREATE TRIGGER IF NOT EXISTS events_no_delete
BEFORE DELETE ON events BEGIN
    SELECT RAISE(ABORT, 'events are append-only');
END;
CREATE TRIGGER IF NOT EXISTS calls_no_update
BEFORE UPDATE ON calls BEGIN
    SELECT RAISE(ABORT, 'calls are append-only');
END;
CREATE TRIGGER IF NOT EXISTS calls_no_delete
BEFORE DELETE ON calls BEGIN
    SELECT RAISE(ABORT, 'calls are append-only');
END;
CREATE TRIGGER IF NOT EXISTS sessions_no_update
BEFORE UPDATE ON sessions BEGIN
    SELECT RAISE(ABORT, 'sessions are append-only');
END;
CREATE TRIGGER IF NOT EXISTS sessions_no_delete
BEFORE DELETE ON sessions BEGIN
    SELECT RAISE(ABORT, 'sessions are append-only');
END;
CREATE TABLE IF NOT EXISTS steps (
    session_id TEXT NOT NULL REFERENCES sessions(id),
    step TEXT NOT NULL,
    PRIMARY KEY (session_id, step)
);
CREATE TRIGGER IF NOT EXISTS steps_no_update
BEFORE UPDATE ON steps BEGIN
    SELECT RAISE(ABORT, 'steps are append-only');
END;
CREATE TRIGGER IF NOT EXISTS steps_no_delete
BEFORE DELETE ON steps BEGIN
    SELECT RAISE(ABORT, 'steps are append-only');
END;
"#;

impl Store {
    /// يفتح الملف أو ينشئه، وينتظر القفل بدل الفشل فورًا.
    pub fn open(path: &Path) -> Result<Self, StoreError> {
        let mut conn = Connection::open(path).map_err(db_error)?;
        conn.busy_timeout(std::time::Duration::from_secs(30))
            .map_err(db_error)?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")
            .map_err(db_error)?;
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(db_error)?;
        if version > 1 {
            return Err(StoreError::Corrupt(
                "database version is newer than supported".into(),
            ));
        }
        {
            let tx = conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(db_error)?;
            tx.execute_batch(SCHEMA).map_err(db_error)?;
            if version < 1 {
                tx.execute_batch("PRAGMA user_version = 1;")
                    .map_err(db_error)?;
            }
            tx.commit().map_err(db_error)?;
        }
        Ok(Self { conn })
    }

    /// `Exists` إن كان المعرّف مستعملًا.
    pub fn create(&mut self, id: &str, required: &[SectionId]) -> Result<(), StoreError> {
        let required_text = serde_json::to_string(required)
            .map_err(|error| StoreError::Corrupt(error.to_string()))?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_error)?;
        match required_for(&tx, id) {
            Ok(_) => return Err(StoreError::Exists),
            Err(StoreError::NotFound) => {}
            Err(error) => return Err(error),
        }
        tx.execute(
            "INSERT INTO sessions (id, required) VALUES (?1, ?2)",
            rusqlite::params![id, required_text],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /// يتحقق من الحدث على أحدث حالة ثم يحفظه، في معاملة واحدة. المرفوض لا يُحفظ.
    pub fn append(&mut self, id: &str, event: &Event) -> Result<Session, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let required = required_for(&tx, id)?;
        let mut session = Session::new(required);
        for stored in events_for(&tx, id)? {
            apply_event(&mut session, &stored).map_err(|error| {
                StoreError::Corrupt(format!("stored event does not apply: {error}"))
            })?;
        }
        apply_event(&mut session, event)?;
        let body =
            serde_json::to_string(event).map_err(|error| StoreError::Corrupt(error.to_string()))?;
        tx.execute(
            "INSERT INTO events (session_id, body) VALUES (?1, ?2)",
            rusqlite::params![id, body],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(session)
    }

    /// يعيد بناء الجلسة من أحداثها.
    pub fn load(&self, id: &str) -> Result<Session, StoreError> {
        let required = required_for(&self.conn, id)?;
        let mut session = Session::new(required);
        for event in events_for(&self.conn, id)? {
            apply_event(&mut session, &event).map_err(|error| {
                StoreError::Corrupt(format!("stored event does not apply: {error}"))
            })?;
        }
        Ok(session)
    }

    /// يُدرج أحداث الخطوة كلها أو لا شيء، مرة واحدة: `Ok(false)` إن ثُبّتت من قبل.
    /// قائمة فارغة تُثبّت الخطوة. الجدول `steps` إضافة فقط كغيره.
    /// و`open` يضبط `PRAGMA user_version = 1` ويرفض ما هو أحدث.
    pub fn commit_step(
        &mut self,
        id: &str,
        step: &str,
        events: &[Event],
    ) -> Result<bool, StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let required = required_for(&tx, id)?;
        let already = {
            let mut stmt = tx
                .prepare("SELECT 1 FROM steps WHERE session_id = ?1 AND step = ?2")
                .map_err(db_error)?;
            let mut rows = stmt.query(rusqlite::params![id, step]).map_err(db_error)?;
            rows.next().map_err(db_error)?.is_some()
        };
        if already {
            return Ok(false);
        }
        let mut bodies = Vec::with_capacity(events.len());
        for event in events {
            bodies.push(
                serde_json::to_string(event)
                    .map_err(|error| StoreError::Corrupt(error.to_string()))?,
            );
        }
        let mut session = Session::new(required);
        for stored in events_for(&tx, id)? {
            apply_event(&mut session, &stored).map_err(|error| {
                StoreError::Corrupt(format!("stored event does not apply: {error}"))
            })?;
        }
        for event in events {
            apply_event(&mut session, event)?;
        }
        for body in &bodies {
            tx.execute(
                "INSERT INTO events (session_id, body) VALUES (?1, ?2)",
                rusqlite::params![id, body],
            )
            .map_err(db_error)?;
        }
        tx.execute(
            "INSERT INTO steps (session_id, step) VALUES (?1, ?2)",
            rusqlite::params![id, step],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(true)
    }

    pub fn step_done(&self, id: &str, step: &str) -> Result<bool, StoreError> {
        let _required = required_for(&self.conn, id)?;
        let mut stmt = self
            .conn
            .prepare("SELECT 1 FROM steps WHERE session_id = ?1 AND step = ?2")
            .map_err(db_error)?;
        let mut rows = stmt.query(rusqlite::params![id, step]).map_err(db_error)?;
        Ok(rows.next().map_err(db_error)?.is_some())
    }

    /// معرّفات الجلسات بترتيب إنشائها.
    pub fn sessions(&self) -> Result<Vec<String>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM sessions ORDER BY rowid")
            .map_err(db_error)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(db_error)?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row.map_err(db_error)?);
        }
        Ok(ids)
    }

    /// بترتيب الإضافة.
    pub fn events(&self, id: &str) -> Result<Vec<Event>, StoreError> {
        let _required = required_for(&self.conn, id)?;
        events_for(&self.conn, id)
    }

    /// الخطوة نفسها بالطلب نفسه لا تفعل شيئًا؛ بطلب مختلف `StepConflict`.
    pub fn record_call(
        &mut self,
        id: &str,
        step: &str,
        rec: &CallRecord,
    ) -> Result<(), StoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let _required = required_for(&tx, id)?;
        let existing_key = {
            let mut stmt = tx
                .prepare("SELECT request_key FROM calls WHERE session_id = ?1 AND step = ?2")
                .map_err(db_error)?;
            let mut rows = stmt.query(rusqlite::params![id, step]).map_err(db_error)?;
            match rows.next().map_err(db_error)? {
                Some(row) => Some(
                    row.get::<_, String>(0)
                        .map_err(|error| StoreError::Corrupt(error.to_string()))?,
                ),
                None => None,
            }
        };
        if let Some(existing) = existing_key {
            if existing == rec.request_key {
                return Ok(());
            }
            return Err(StoreError::StepConflict);
        }
        let response_text = serde_json::to_string(&rec.response)
            .map_err(|error| StoreError::Corrupt(error.to_string()))?;
        let cost = i64::try_from(rec.cost.0)
            .map_err(|_| StoreError::Corrupt("cost out of range".into()))?;
        tx.execute(
            "INSERT INTO calls (session_id, step, request_key, response, cost) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, step, rec.request_key, response_text, cost],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    /// استدعاء محفوظ لهذه الخطوة إن وُجد.
    pub fn call(&self, id: &str, step: &str) -> Result<Option<CallRecord>, StoreError> {
        let _required = required_for(&self.conn, id)?;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT request_key, response, cost FROM calls WHERE session_id = ?1 AND step = ?2",
            )
            .map_err(db_error)?;
        let mut rows = stmt.query(rusqlite::params![id, step]).map_err(db_error)?;
        match rows.next().map_err(db_error)? {
            None => Ok(None),
            Some(row) => {
                let request_key: String = row
                    .get(0)
                    .map_err(|error| StoreError::Corrupt(error.to_string()))?;
                let response_text: String = row
                    .get(1)
                    .map_err(|error| StoreError::Corrupt(error.to_string()))?;
                let response: Response = serde_json::from_str(&response_text)
                    .map_err(|error| StoreError::Corrupt(error.to_string()))?;
                let cost: i64 = row
                    .get(2)
                    .map_err(|error| StoreError::Corrupt(error.to_string()))?;
                let cost = u64::try_from(cost)
                    .map_err(|_| StoreError::Corrupt("negative stored cost".into()))?;
                Ok(Some(CallRecord {
                    request_key,
                    response,
                    cost: MicroUsd(cost),
                }))
            }
        }
    }

    /// مجموع كلفة استدعاءات الجلسة.
    pub fn spent(&self, id: &str) -> Result<MicroUsd, StoreError> {
        let _required = required_for(&self.conn, id)?;
        let mut stmt = self
            .conn
            .prepare("SELECT cost FROM calls WHERE session_id = ?1")
            .map_err(db_error)?;
        let mut rows = stmt.query(rusqlite::params![id]).map_err(db_error)?;
        let mut total: u64 = 0;
        while let Some(row) = rows.next().map_err(db_error)? {
            let cost: i64 = row
                .get(0)
                .map_err(|error| StoreError::Corrupt(error.to_string()))?;
            let cost = u64::try_from(cost)
                .map_err(|_| StoreError::Corrupt("negative stored cost".into()))?;
            total = total.saturating_add(cost);
        }
        Ok(MicroUsd(total))
    }
}

fn db_error(error: rusqlite::Error) -> StoreError {
    StoreError::Db(error.to_string())
}

fn required_for(conn: &Connection, id: &str) -> Result<Vec<SectionId>, StoreError> {
    let mut stmt = conn
        .prepare("SELECT required FROM sessions WHERE id = ?1")
        .map_err(db_error)?;
    let mut rows = stmt.query(rusqlite::params![id]).map_err(db_error)?;
    match rows.next().map_err(db_error)? {
        Some(row) => {
            let text: String = row
                .get(0)
                .map_err(|error| StoreError::Corrupt(error.to_string()))?;
            serde_json::from_str::<Vec<SectionId>>(&text)
                .map_err(|error| StoreError::Corrupt(error.to_string()))
        }
        None => Err(StoreError::NotFound),
    }
}

fn events_for(conn: &Connection, id: &str) -> Result<Vec<Event>, StoreError> {
    let mut stmt = conn
        .prepare("SELECT body FROM events WHERE session_id = ?1 ORDER BY seq ASC")
        .map_err(db_error)?;
    let mut rows = stmt.query(rusqlite::params![id]).map_err(db_error)?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().map_err(db_error)? {
        let body: String = row
            .get(0)
            .map_err(|error| StoreError::Corrupt(error.to_string()))?;
        events.push(
            serde_json::from_str::<Event>(&body)
                .map_err(|error| StoreError::Corrupt(error.to_string()))?,
        );
    }
    Ok(events)
}

fn apply_event(session: &mut Session, event: &Event) -> Result<(), RuleError> {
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
