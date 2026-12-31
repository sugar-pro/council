//! مزوّد متوافق مع واجهة OpenAI (`POST {base_url}/chat/completions`).
//! التواقيع العامة عقدٌ يملكه المراجع.

use crate::{Provider, ProviderError, Request, Response};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// لا يشتق `Debug`: المفتاح لا يُطبع أبدًا.
pub struct OpenAiCompatible {
    url: String,
    api_key: String,
    client: reqwest::Client,
}

impl std::fmt::Debug for OpenAiCompatible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenAiCompatible")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl OpenAiCompatible {
    /// `https` فقط، أو `http` لهذا الجهاز (ودون وسيط). لا بيانات دخول ولا استعلام في العنوان. لا يتبع التحويل.
    pub fn new(base_url: &str, api_key: String, timeout: Duration) -> Result<Self, ProviderError> {
        fn invalid(message: &'static str) -> ProviderError {
            ProviderError::Permanent(message.into())
        }
        let url = reqwest::Url::parse(base_url).map_err(|_| invalid("invalid base url"))?;
        if !url.username().is_empty() || url.password().is_some() || url.query().is_some() {
            return Err(invalid("base url must not contain credentials or a query"));
        }
        let host = url.host_str().unwrap_or_default();
        let local = host.eq_ignore_ascii_case("localhost")
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        match url.scheme() {
            "https" => {}
            "http" if local => {}
            _ => {
                return Err(invalid("base url must use https or http on this machine"));
            }
        }
        let mut builder = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none());
        if local {
            builder = builder.no_proxy();
        }
        let client = builder
            .build()
            .map_err(|_| invalid("failed to build http client"))?;
        Ok(Self {
            url: format!("{}/chat/completions", base_url.trim_end_matches('/')),
            api_key,
            client,
        })
    }
}

#[async_trait]
impl Provider for OpenAiCompatible {
    async fn complete(&self, req: &Request) -> Result<Response, ProviderError> {
        let body = ChatRequest {
            model: &req.model,
            max_tokens: req.max_output_tokens,
            messages: vec![
                WireMessage {
                    role: "system",
                    content: &req.system,
                },
                WireMessage {
                    role: "user",
                    content: &req.user,
                },
            ],
        };
        let response = self
            .client
            .post(&self.url)
            .bearer_auth(&self.api_key)
            .json(&body)
            .send()
            .await;
        let response = match response {
            Ok(response) => response,
            Err(_) => {
                return Err(ProviderError::Transient("provider request failed".into()));
            }
        };
        let status = response.status();
        let text = match response.text().await {
            Ok(text) => text,
            Err(_) => {
                return Err(ProviderError::Transient(
                    "failed to read provider response".into(),
                ));
            }
        };
        if !status.is_success() {
            let snippet = sanitized_snippet(&self.api_key, &text);
            let message = format!(
                "provider responded with status {}: {snippet}",
                status.as_u16()
            );
            return Err(if is_transient_status(status.as_u16()) {
                ProviderError::Transient(message)
            } else {
                ProviderError::Permanent(message)
            });
        }
        parse_chat_response(&text, req)
    }
}

fn is_transient_status(status: u16) -> bool {
    status == 408 || status == 429 || (500..=599).contains(&status)
}

/// يحذف المفتاح من النص قبل تقصيره، فلا يظهر في خطأ أبدًا.
fn sanitized_snippet(api_key: &str, text: &str) -> String {
    let cleaned = if api_key.is_empty() {
        text.to_string()
    } else {
        text.replace(api_key, "[redacted]")
    };
    cleaned.chars().take(200).collect()
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    messages: Vec<WireMessage<'a>>,
}

#[derive(Serialize)]
struct WireMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatReply {
    choices: Vec<Choice>,
    #[serde(default)]
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Choice {
    message: ChoiceMessage,
}

#[derive(Deserialize)]
struct ChoiceMessage {
    #[serde(default)]
    content: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    #[serde(default)]
    prompt_tokens: Option<u64>,
    #[serde(default)]
    completion_tokens: Option<u64>,
}

fn parse_chat_response(text: &str, req: &Request) -> Result<Response, ProviderError> {
    let reply: ChatReply = serde_json::from_str(text)
        .map_err(|_| ProviderError::Permanent("invalid provider response".into()))?;
    let first = reply
        .choices
        .into_iter()
        .next()
        .ok_or_else(|| ProviderError::Permanent("provider response has no choices".into()))?;
    let estimated_in = (req.system.len() + req.user.len()) as u64;
    let (tokens_in, tokens_out) = match reply.usage {
        Some(usage) => (
            usage.prompt_tokens.unwrap_or(estimated_in),
            usage
                .completion_tokens
                .unwrap_or(u64::from(req.max_output_tokens)),
        ),
        None => (estimated_in, u64::from(req.max_output_tokens)),
    };
    Ok(Response {
        text: first.message.content.unwrap_or_default(),
        tokens_in,
        tokens_out,
    })
}
