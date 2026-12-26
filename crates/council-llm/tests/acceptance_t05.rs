//! T05 — المزوّد المتوافق مع OpenAI، على خادم محلي وهمي. ملف محمي.
use council_llm::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const KEY: &str = "sk-test-KEY-123";

/// خادم يرد مرة بعد مرة بالحالة والجسم المعطيين، ويحفظ ما استلمه.
async fn serve(status: &'static str, body: String) -> (String, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1/", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(String::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                let Some((head, rest)) = text.split_once("\r\n\r\n") else {
                    if n == 0 {
                        break;
                    } else {
                        continue;
                    }
                };
                let len = head
                    .lines()
                    .filter_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(str::to_owned)
                    })
                    .find_map(|v| v.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if rest.len() >= len || n == 0 {
                    break;
                }
            }
            log.lock().unwrap().push_str(&String::from_utf8_lossy(&got));
            let reply = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (base, seen)
}

fn req() -> Request {
    Request {
        model: "m1".into(),
        system: "sys".into(),
        user: "سؤال".into(),
        max_output_tokens: 77,
    }
}
async fn ask(status: &'static str, body: &str) -> Result<Response, ProviderError> {
    let (base, _) = serve(status, body.into()).await;
    OpenAiCompatible::new(&base, KEY.into(), Duration::from_secs(5))
        .unwrap()
        .complete(&req())
        .await
}

#[tokio::test]
async fn sends_the_expected_request_and_reads_the_answer() {
    let body = r#"{"choices":[{"message":{"content":"جواب"}}],"usage":{"prompt_tokens":11,"completion_tokens":7}}"#;
    let (base, seen) = serve("200 OK", body.into()).await;
    let p = OpenAiCompatible::new(&base, KEY.into(), Duration::from_secs(5)).unwrap();
    let r = p.complete(&req()).await.unwrap();
    assert_eq!(
        r,
        Response {
            text: "جواب".into(),
            tokens_in: 11,
            tokens_out: 7
        }
    );
    let sent = seen.lock().unwrap().clone();
    assert!(sent.starts_with("POST /v1/chat/completions "), "{sent}");
    assert!(sent.to_ascii_lowercase().contains(&format!(
        "authorization: bearer {}",
        KEY.to_ascii_lowercase()
    )));
    let json = sent.split_once("\r\n\r\n").unwrap().1;
    for part in [
        r#""model":"m1""#,
        r#""max_tokens":77"#,
        r#""role":"system""#,
        "سؤال",
    ] {
        assert!(json.contains(part), "missing {part} in {json}");
    }
}

#[tokio::test]
async fn a_paid_answer_is_never_turned_into_an_error() {
    // لا محتوى (استُنفدت الرموز): نص فارغ مع كلفته.
    let body = r#"{"choices":[{"message":{"content":null},"finish_reason":"length"}],"usage":{"prompt_tokens":5,"completion_tokens":77}}"#;
    assert_eq!(
        ask("200 OK", body).await.unwrap(),
        Response {
            text: String::new(),
            tokens_in: 5,
            tokens_out: 77
        }
    );
    // لا usage: تقدير لا يقل عن الحقيقة.
    let r = ask("200 OK", r#"{"choices":[{"message":{"content":"x"}}]}"#)
        .await
        .unwrap();
    assert!(r.tokens_in >= "sys".len() as u64 + "سؤال".len() as u64);
    assert_eq!(r.tokens_out, 77);
}

#[tokio::test]
async fn errors_are_classified() {
    for s in [
        "429 Too Many Requests",
        "408 Request Timeout",
        "500 Internal Server Error",
        "503 Service Unavailable",
    ] {
        assert!(
            matches!(ask(s, "{}").await, Err(ProviderError::Transient(_))),
            "{s}"
        );
    }
    for s in [
        "400 Bad Request",
        "401 Unauthorized",
        "404 Not Found",
        "302 Found",
    ] {
        assert!(
            matches!(ask(s, "{}").await, Err(ProviderError::Permanent(_))),
            "{s}"
        );
    }
    assert!(matches!(
        ask("200 OK", "<html>").await,
        Err(ProviderError::Permanent(_))
    ));
    assert!(matches!(
        ask("200 OK", r#"{"choices":[]}"#).await,
        Err(ProviderError::Permanent(_))
    ));
    let dead =
        OpenAiCompatible::new("http://127.0.0.1:1/v1", KEY.into(), Duration::from_secs(2)).unwrap();
    assert!(matches!(
        dead.complete(&req()).await,
        Err(ProviderError::Transient(_))
    ));
}

#[tokio::test]
async fn the_key_never_appears_in_errors_or_debug() {
    let long = format!("{}{KEY}{}", "خ".repeat(290), "ط".repeat(5000));
    for s in ["401 Unauthorized", "500 Internal Server Error"] {
        let e = ask(s, &long).await.unwrap_err();
        let shown = format!("{e} {e:?}");
        assert!(!shown.contains("sk-test"), "{shown}");
        assert!(shown.chars().count() < 1000, "error body must be shortened");
    }
    let p = OpenAiCompatible::new("https://example.com/v1", KEY.into(), Duration::from_secs(1))
        .unwrap();
    assert!(!format!("{p:?}").contains("sk-test"));
}

#[test]
fn the_key_is_only_sent_over_https_or_to_this_machine() {
    let new = |u: &str| OpenAiCompatible::new(u, KEY.into(), Duration::from_secs(1));
    for bad in [
        "http://example.com/v1",
        "ftp://example.com",
        "not a url",
        "https://u:p@example.com/v1",
        "http://127.0.0.1.evil.com/v1",
    ] {
        assert!(new(bad).is_err(), "{bad}");
    }
    for good in [
        "https://example.com/v1",
        "http://127.0.0.1:8080/v1",
        "http://localhost:11434/v1",
    ] {
        assert!(new(good).is_ok(), "{good}");
    }
}
