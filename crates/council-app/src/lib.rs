//! إعداد المجلس من `council.toml`. التواقيع العامة عقدٌ يملكه المراجع.

// مؤقت: احذف السطر التالي عند إتمام T05.
#![allow(unused_variables, unused_imports, dead_code)]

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
    todo!()
}

/// يرفض المجهول والناقص. رسالة الخطأ لا تقتبس من الملف أي قيمة.
pub fn parse_config(text: &str) -> Result<Config, ConfigError> {
    todo!()
}
