//! مزوّد متوافق مع واجهة OpenAI (`POST {base_url}/chat/completions`).
//! التواقيع العامة عقدٌ يملكه المراجع.

// مؤقت: احذف السطر التالي عند إتمام T05.
#![allow(unused_variables, unused_imports, dead_code)]

use crate::{Provider, ProviderError, Request, Response};
use async_trait::async_trait;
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
        todo!()
    }
}

#[async_trait]
impl Provider for OpenAiCompatible {
    async fn complete(&self, req: &Request) -> Result<Response, ProviderError> {
        todo!()
    }
}
