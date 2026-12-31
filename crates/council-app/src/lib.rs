//! إعداد المجلس من `council.toml`. التواقيع العامة عقدٌ يملكه المراجع.

mod engine;
pub mod server;
pub use engine::{Engine, EngineError, RoundReport};

use council_llm::{MicroUsd, Price};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Depth {
    Quick,
    Balanced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Advisor,
    Critic,
    Ruler,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: String,
    pub role: Role,
    pub base_url: String,
    pub model: String,
    /// اسم متغير البيئة الذي فيه المفتاح، لا المفتاح نفسه.
    pub api_key_env: String,
    pub input_per_mtok: MicroUsd,
    pub output_per_mtok: MicroUsd,
    pub persona: Option<String>,
    pub max_output_tokens: u32,
}

impl Member {
    pub fn price(&self) -> Price {
        Price {
            input_per_mtok: self.input_per_mtok,
            output_per_mtok: self.output_per_mtok,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub depth: Depth,
    pub max_cost: MicroUsd,
    /// مرتبون حسب المعرّف.
    pub members: Vec<Member>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("config: {0}")]
pub struct ConfigError(pub String);

/// مبلغ بالدولار نصًا ("2.00") إلى ميكرو دولار بدقة تامة. أرقام ونقطة فقط، وست خانات عشرية على الأكثر.
pub fn parse_usd(text: &str) -> Result<MicroUsd, ConfigError> {
    fn invalid() -> ConfigError {
        ConfigError("invalid money amount".into())
    }
    if text.is_empty() {
        return Err(invalid());
    }
    let mut seen_dot = false;
    for ch in text.chars() {
        match ch {
            '0'..='9' => {}
            '.' if !seen_dot => seen_dot = true,
            _ => return Err(invalid()),
        }
    }
    let (integer, fraction) = match text.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (text, None),
    };
    if integer.is_empty() {
        return Err(invalid());
    }
    if let Some(fraction) = fraction {
        if fraction.is_empty() || fraction.len() > 6 {
            return Err(invalid());
        }
    }
    let whole: u64 = integer.parse().map_err(|_| invalid())?;
    let mut micros = whole.checked_mul(1_000_000).ok_or_else(invalid)?;
    if let Some(fraction) = fraction {
        let mut part: u64 = fraction.parse().map_err(|_| invalid())?;
        for _ in fraction.len()..6 {
            part = part.checked_mul(10).ok_or_else(invalid)?;
        }
        micros = micros.checked_add(part).ok_or_else(invalid)?;
    }
    Ok(MicroUsd(micros))
}

/// يرفض المجهول والناقص. رسالة الخطأ لا تقتبس من الملف أي قيمة.
pub fn parse_config(text: &str) -> Result<Config, ConfigError> {
    fn invalid(message: &str) -> ConfigError {
        ConfigError(message.into())
    }
    let root: toml::Value = toml::from_str(text).map_err(|_| invalid("invalid TOML"))?;
    let root = root
        .as_table()
        .ok_or_else(|| invalid("config root must be a table"))?;
    for key in root.keys() {
        if key != "session" && key != "members" {
            return Err(invalid("unknown top-level key"));
        }
    }
    let session = root
        .get("session")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| invalid("missing or invalid session table"))?;
    for key in session.keys() {
        if key != "depth" && key != "max_cost_usd" {
            return Err(invalid("unknown session key"));
        }
    }
    let depth = match session.get("depth").and_then(toml::Value::as_str) {
        Some("quick") => Depth::Quick,
        Some("balanced") => Depth::Balanced,
        _ => return Err(invalid("invalid session depth")),
    };
    let max_cost_text = session
        .get("max_cost_usd")
        .and_then(toml::Value::as_str)
        .ok_or_else(|| invalid("missing session max_cost_usd"))?;
    let max_cost = parse_usd(max_cost_text)?;
    if max_cost.0 == 0 {
        return Err(invalid("session max_cost_usd must be positive"));
    }
    let members_table = root
        .get("members")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| invalid("missing or invalid members table"))?;
    if members_table.is_empty() {
        return Err(invalid("no members defined"));
    }
    let mut members = Vec::new();
    for (id, value) in members_table {
        if id.is_empty() {
            return Err(invalid("empty member id"));
        }
        let fields = value
            .as_table()
            .ok_or_else(|| invalid("member must be a table"))?;
        for key in fields.keys() {
            match key.as_str() {
                "role"
                | "base_url"
                | "model"
                | "api_key_env"
                | "input_usd_per_mtok"
                | "output_usd_per_mtok"
                | "max_output_tokens"
                | "persona" => {}
                _ => return Err(invalid("unknown member key")),
            }
        }
        let role = match required_str(fields, "role")? {
            "advisor" => Role::Advisor,
            "critic" => Role::Critic,
            "ruler" => Role::Ruler,
            _ => return Err(invalid("invalid member role")),
        };
        let base_url = required_str(fields, "base_url")?.to_string();
        let model = required_str(fields, "model")?.to_string();
        let api_key_env = required_str(fields, "api_key_env")?.to_string();
        if !valid_env_name(&api_key_env) {
            return Err(invalid("invalid api key env name"));
        }
        let input_per_mtok = parse_usd(required_str(fields, "input_usd_per_mtok")?)?;
        let output_per_mtok = parse_usd(required_str(fields, "output_usd_per_mtok")?)?;
        let max_output = fields
            .get("max_output_tokens")
            .and_then(toml::Value::as_integer)
            .ok_or_else(|| invalid("missing member max_output_tokens"))?;
        let max_output_tokens = u32::try_from(max_output)
            .map_err(|_| invalid("member max_output_tokens out of range"))?;
        if max_output_tokens == 0 {
            return Err(invalid("member max_output_tokens must be positive"));
        }
        let persona = match fields.get("persona") {
            None => None,
            Some(toml::Value::String(text)) => Some(text.clone()),
            Some(_) => return Err(invalid("member persona must be a string")),
        };
        members.push(Member {
            id: id.clone(),
            role,
            base_url,
            model,
            api_key_env,
            input_per_mtok,
            output_per_mtok,
            persona,
            max_output_tokens,
        });
    }
    let required_roles: &[Role] = match depth {
        Depth::Balanced => &[Role::Advisor, Role::Critic, Role::Ruler],
        Depth::Quick => &[Role::Advisor, Role::Critic],
    };
    for required in required_roles {
        if !members.iter().any(|member| member.role == *required) {
            return Err(invalid("missing required member role"));
        }
    }
    members.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Config {
        depth,
        max_cost,
        members,
    })
}

fn required_str<'a>(
    table: &'a toml::map::Map<String, toml::Value>,
    key: &str,
) -> Result<&'a str, ConfigError> {
    table
        .get(key)
        .and_then(toml::Value::as_str)
        .ok_or_else(|| ConfigError("missing or invalid member field".into()))
}

fn valid_env_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first == '_' || first.is_ascii_uppercase() => {}
        _ => return false,
    }
    chars.all(|ch| ch == '_' || ch.is_ascii_uppercase() || ch.is_ascii_digit())
}
