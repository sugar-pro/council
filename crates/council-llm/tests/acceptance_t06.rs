//! T06 — الوسيط (proxy) يُعطَّل للعناوين المحلية فقط. ملف محمي.
use council_llm::*;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

#[tokio::test]
async fn a_remote_provider_uses_the_system_proxy() {
    let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", proxy.local_addr().unwrap());
    for name in [
        "NO_PROXY",
        "no_proxy",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        std::env::remove_var(name);
    }
    std::env::set_var("HTTPS_PROXY", &url);
    let seen = tokio::spawn(async move {
        let (mut sock, _) = proxy.accept().await.unwrap();
        let mut buf = [0u8; 256];
        let n = sock.read(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf[..n]).to_string()
    });
    let p = OpenAiCompatible::new(
        "https://provider.invalid/v1",
        "k".into(),
        Duration::from_secs(3),
    )
    .unwrap();
    let req = Request {
        model: "m".into(),
        system: "s".into(),
        user: "u".into(),
        max_output_tokens: 1,
    };
    let _ = p.complete(&req).await;
    let head = tokio::time::timeout(Duration::from_secs(3), seen)
        .await
        .expect("proxy was not used")
        .unwrap();
    assert!(head.starts_with("CONNECT provider.invalid:443"), "{head}");
}
