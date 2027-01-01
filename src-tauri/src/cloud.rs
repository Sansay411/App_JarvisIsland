//! Jarvis Cloud, by subscription. DeepSeek and Yandex SpeechKit sit behind a
//! Cloudflare Worker (`cloud/` in the repo) that holds the keys; the app never
//! sees them. Each install registers once and keeps a signed device token in
//! the credential store; an access code from the bot opens the cloud for it.
//! Without a plan the Worker answers 424 with `jarvis_paid`, over a daily cap
//! 429 with `jarvis_limit`.

use std::sync::LazyLock;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};
use crate::store::secrets;

pub const BASE: &str = "https://jarvis-cloud.credo-x5.workers.dev";
/// OpenAI-compatible base URL of the chat model.
pub const API: &str = "https://jarvis-cloud.credo-x5.workers.dev/v1";

const UA: &str = concat!("JARVIS/", env!("CARGO_PKG_VERSION"));

/// Whether a provider URL points at Jarvis Cloud.
pub fn is_cloud(base_url: &str) -> bool {
    crate::ai::origin_of(base_url) == BASE
}

static TOKEN: Mutex<Option<String>> = Mutex::new(None);
static REGISTERING: Mutex<()> = Mutex::new(());

/// Code and message of an error of the Worker's own.
fn own_error(body: &str) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let text = |p| {
        v.pointer(p)
            .and_then(|m| m.as_str())
            .unwrap_or("")
            .to_string()
    };
    let code = text("/error/code");
    code.starts_with("jarvis_")
        .then(|| (code, text("/error/message")))
}

/// The message of a `jarvis_limit` refusal.
pub fn limit_message(body: &str) -> Option<String> {
    let (code, message) = own_error(body)?;
    (code == "jarvis_limit").then(|| {
        if message.is_empty() {
            "Дневной лимит Jarvis Cloud исчерпан.".into()
        } else {
            message
        }
    })
}

/// A refusal about the subscription or the service itself (HTTP 424): its own
/// words, because there is nothing to repeat and nothing to fix in the request.
pub fn refusal(body: &str) -> Option<AppError> {
    let (code, message) = own_error(body)?;
    match code.as_str() {
        "jarvis_paid" => Some(AppError::CloudPaid(message)),
        "jarvis_down" => Some(AppError::Provider(message)),
        _ => None,
    }
}

static UNPAID_SINCE: Mutex<Option<Instant>> = Mutex::new(None);

/// Remembers whether the cloud answers this computer.
pub fn note_plan(paid: bool) {
    *UNPAID_SINCE.lock() = (!paid).then(Instant::now);
}

/// The cloud has lately said there is no plan: no use as a backup model.
pub fn known_unpaid() -> bool {
    UNPAID_SINCE
        .lock()
        .is_some_and(|t| t.elapsed() < Duration::from_secs(3600))
}

fn register() -> AppResult<String> {
    let http = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(UA)
        .build()?;
    let res = http
        .post(format!("{BASE}/v1/register"))
        .send()
        .map_err(|e| AppError::Network(format!("Jarvis Cloud недоступен: {e}")))?;
    let status = res.status();
    let body = res.text().unwrap_or_default();
    if !status.is_success() {
        return Err(AppError::Provider(limit_message(&body).unwrap_or_else(
            || {
                format!(
                    "Jarvis Cloud временно не выдал токен устройства (HTTP {})",
                    status.as_u16()
                )
            },
        )));
    }
    let v: serde_json::Value = serde_json::from_str(&body)?;
    v["token"]
        .as_str()
        .filter(|t| t.starts_with("j1."))
        .map(str::to_string)
        .ok_or_else(|| AppError::Provider("Jarvis Cloud временно ответил без токена".into()))
}

/// The device token, registering this install on first use. Blocks; the
/// network call runs on its own thread, so this is safe from any context.
pub fn token_blocking() -> AppResult<String> {
    if let Some(t) = TOKEN.lock().clone() {
        return Ok(t);
    }
    let _once = REGISTERING.lock();
    if let Some(t) = TOKEN.lock().clone() {
        return Ok(t);
    }
    if let Some(t) = secrets::get(secrets::CLOUD_TOKEN)
        .ok()
        .flatten()
        .filter(|t| t.starts_with("j1."))
    {
        *TOKEN.lock() = Some(t.clone());
        return Ok(t);
    }
    let t = std::thread::spawn(register)
        .join()
        .map_err(|_| AppError::internal("Jarvis Cloud: регистрация упала"))??;
    if let Err(e) = secrets::set(secrets::CLOUD_TOKEN, &t) {
        tracing::warn!("cloud token kept in memory only: {e}");
    }
    tracing::info!("registered with Jarvis Cloud");
    *TOKEN.lock() = Some(t.clone());
    Ok(t)
}

pub async fn token() -> AppResult<String> {
    if let Some(t) = TOKEN.lock().clone() {
        return Ok(t);
    }
    tokio::task::spawn_blocking(token_blocking)
        .await
        .map_err(|e| AppError::internal(e.to_string()))?
}

/// The server refused the token: get a new one on the next request.
pub fn forget_token() {
    *TOKEN.lock() = None;
    let _ = secrets::delete(secrets::CLOUD_TOKEN);
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaCounter {
    pub used: u64,
    pub limit: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudPlan {
    /// Epoch milliseconds.
    pub until: i64,
    /// Computers one code opens.
    pub devices: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudStatus {
    pub day: String,
    pub resets_in: u64,
    #[serde(default)]
    pub plan: Option<CloudPlan>,
    pub chat: QuotaCounter,
    pub tts: QuotaCounter,
    pub stt_seconds: QuotaCounter,
}

fn status_http_client() -> reqwest::Client {
    static CLIENT: LazyLock<reqwest::Client> = LazyLock::new(|| {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(90))
            .user_agent(UA)
            .build()
            .expect("cloud status http client")
    });
    CLIENT.clone()
}

async fn fetch_status_with<FToken, Fut, FForget>(
    client: &reqwest::Client,
    base_url: &str,
    // An access code to open the cloud with; None only looks.
    code: Option<&str>,
    mut get_token: FToken,
    mut forget: FForget,
) -> AppResult<CloudStatus>
where
    FToken: FnMut() -> Fut,
    Fut: std::future::Future<Output = AppResult<String>>,
    FForget: FnMut(),
{
    for attempt in 0..2 {
        let tok = get_token().await?;
        let base = base_url.trim_end_matches('/');
        let request = match code {
            Some(code) => client
                .post(format!("{base}/v1/subscription"))
                .json(&serde_json::json!({ "code": code })),
            None => client.get(format!("{base}/v1/status")),
        };
        let res = request.bearer_auth(&tok).send().await.map_err(|e| {
            let e = e.without_url();
            if e.is_timeout() {
                AppError::Timeout("Jarvis Cloud не ответил вовремя".into())
            } else {
                AppError::Network(
                    "Нет связи с Jarvis Cloud. Проверьте подключение к интернету.".into(),
                )
            }
        })?;
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        match status {
            200 => {
                return serde_json::from_str::<CloudStatus>(&body).map_err(|_| {
                    AppError::Provider("Jarvis Cloud вернул неожиданный ответ".into())
                });
            }
            401 => {
                forget();
                if attempt == 0 {
                    continue;
                }
                return Err(AppError::Provider(
                    "Jarvis Cloud не принял токен устройства".into(),
                ));
            }
            429 => {
                return Err(AppError::Provider(
                    limit_message(&body)
                        .unwrap_or_else(|| "Превышен лимит запросов Jarvis Cloud".into()),
                ));
            }
            // A wrong or an ended code, in the Worker's words.
            404 | 410 if own_error(&body).is_some_and(|(c, _)| c == "jarvis_code") => {
                return Err(AppError::InvalidInput(
                    own_error(&body).map(|(_, m)| m).unwrap_or_default(),
                ));
            }
            s => {
                return Err(AppError::Provider(format!(
                    "Jarvis Cloud временно недоступен (HTTP {s})"
                )));
            }
        }
    }
    Err(AppError::Provider(
        "Jarvis Cloud не принял токен устройства".into(),
    ))
}

/// The plan of this computer and what is used of it today (`GET /v1/status`).
/// On HTTP 401, forgets the stored device token, registers a fresh one, and
/// retries once.
pub async fn status() -> AppResult<CloudStatus> {
    connect(None).await
}

/// Opens the cloud on this computer with an access code from the bot.
pub async fn activate(code: &str) -> AppResult<CloudStatus> {
    connect(Some(code)).await
}

async fn connect(code: Option<&str>) -> AppResult<CloudStatus> {
    let now = fetch_status_with(&status_http_client(), BASE, code, token, forget_token).await?;
    note_plan(now.plan.is_some());
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_urls_are_recognised_by_origin() {
        assert!(is_cloud(API));
        assert!(is_cloud("https://JARVIS-cloud.credo-x5.workers.dev/v1/"));
        assert!(!is_cloud("https://api.deepseek.com/v1"));
        assert!(!is_cloud(
            "https://jarvis-cloud.credo-x5.workers.dev.evil.com/v1"
        ));
    }

    #[test]
    fn only_limit_refusals_carry_their_message() {
        let body = r#"{"error":{"message":"Дневной лимит","code":"jarvis_limit"}}"#;
        assert_eq!(limit_message(body).as_deref(), Some("Дневной лимит"));
        assert_eq!(
            limit_message(r#"{"error":{"message":"x","code":"jarvis_error"}}"#),
            None
        );
        assert_eq!(limit_message("<html>"), None);
    }

    #[test]
    fn a_missing_plan_is_told_from_a_service_that_is_down() {
        let paid = refusal(r#"{"error":{"message":"По подписке","code":"jarvis_paid"}}"#).unwrap();
        assert_eq!(
            (paid.code(), paid.to_string().as_str()),
            ("jarvis_paid", "По подписке")
        );
        let down = refusal(r#"{"error":{"message":"Недоступен","code":"jarvis_down"}}"#).unwrap();
        assert_eq!(down.code(), "provider");
        assert!(refusal(r#"{"error":{"message":"x","code":"jarvis_limit"}}"#).is_none());
        assert!(refusal("Failed Dependency").is_none());
    }

    #[tokio::test]
    async fn a_code_opens_the_plan_and_a_wrong_one_says_why() {
        let (base, rx, handle) = spawn_mock_status_server(vec![
            (
                "200 OK",
                r#"{"day":"2027-01-02","resetsIn":1,"plan":{"until":1800000000000,"devices":3},"chat":{"used":0,"limit":200},"tts":{"used":0,"limit":300},"sttSeconds":{"used":0,"limit":1200}}"#,
            ),
            (
                "404 Not Found",
                r#"{"error":{"message":"Такого кода нет.","code":"jarvis_code"}}"#,
            ),
        ]);
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let token = || async { Ok("j1.a.b".to_string()) };
        let open = fetch_status_with(&client, &base, Some("JV-1"), token, || {})
            .await
            .unwrap();
        assert_eq!(open.plan.unwrap().devices, 3);
        assert!(rx.recv().unwrap().starts_with("POST /v1/subscription "));
        let wrong = fetch_status_with(&client, &base, Some("JV-2"), token, || {})
            .await
            .unwrap_err();
        assert_eq!(wrong.to_string(), "Такого кода нет.");
        handle.join().unwrap();
    }

    fn spawn_mock_status_server(
        responses: Vec<(&'static str, &'static str)>,
    ) -> (
        String,
        std::sync::mpsc::Receiver<String>,
        std::thread::JoinHandle<()>,
    ) {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        let (tx, rx) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            for (status_line, body) in responses {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let _ = tx.send(req);
                let reply = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.flush();
            }
        });
        (format!("http://{addr}"), rx, handle)
    }

    #[test]
    fn cloud_status_deserializes_worker_contract_and_serializes_camel_case() {
        let raw = r#"{"day":"2026-12-24","resetsIn":14520,"chat":{"used":42,"limit":300},"tts":{"used":12,"limit":300},"sttSeconds":{"used":185,"limit":1200}}"#;
        let parsed: CloudStatus = serde_json::from_str(raw).expect("parse CloudStatus");
        assert_eq!(parsed.day, "2026-12-24");
        assert_eq!(parsed.resets_in, 14520);
        assert_eq!(
            parsed.chat,
            QuotaCounter {
                used: 42,
                limit: 300
            }
        );
        assert_eq!(
            parsed.tts,
            QuotaCounter {
                used: 12,
                limit: 300
            }
        );
        assert_eq!(
            parsed.stt_seconds,
            QuotaCounter {
                used: 185,
                limit: 1200
            }
        );

        let encoded = serde_json::to_value(&parsed).expect("serialize CloudStatus");
        assert_eq!(encoded["resetsIn"], 14520);
        assert_eq!(encoded["sttSeconds"]["used"], 185);
        assert_eq!(encoded["sttSeconds"]["limit"], 1200);
    }

    #[tokio::test]
    async fn status_retries_once_on_401_after_forgetting_token() {
        let body = r#"{"day":"2026-12-24","resetsIn":3600,"chat":{"used":10,"limit":300},"tts":{"used":5,"limit":300},"sttSeconds":{"used":60,"limit":1200}}"#;
        let (base, rx, handle) = spawn_mock_status_server(vec![
            (
                "401 Unauthorized",
                r#"{"error":{"message":"bad token","code":"jarvis_error"}}"#,
            ),
            ("200 OK", body),
        ]);
        let tokens = std::sync::Arc::new(Mutex::new(vec![
            "j1.fresh.token".to_string(),
            "j1.stale.token".to_string(),
        ]));
        let forgot = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("test client");

        let tokens_ref = tokens.clone();
        let forgot_ref = forgot.clone();
        let result = fetch_status_with(
            &client,
            &base,
            None,
            move || {
                let tok = tokens_ref.lock().pop().expect("token");
                async move { Ok(tok) }
            },
            move || {
                forgot_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            },
        )
        .await
        .expect("retry after 401 should succeed");

        handle.join().expect("server thread");
        assert_eq!(forgot.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(result.chat.used, 10);
        assert_eq!(result.resets_in, 3600);

        let first_req = rx.recv().expect("first request");
        let second_req = rx.recv().expect("second request");
        assert!(first_req.contains("GET /v1/status "));
        assert!(first_req
            .to_ascii_lowercase()
            .contains("authorization: bearer j1.stale.token"));
        assert!(second_req
            .to_ascii_lowercase()
            .contains("authorization: bearer j1.fresh.token"));
    }

    #[tokio::test]
    async fn status_does_not_retry_past_second_401_and_hides_token() {
        let (base, _rx, handle) = spawn_mock_status_server(vec![
            (
                "401 Unauthorized",
                r#"{"error":{"message":"bad","code":"jarvis_error"}}"#,
            ),
            (
                "401 Unauthorized",
                r#"{"error":{"message":"still bad","code":"jarvis_error"}}"#,
            ),
        ]);
        let calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let forgot = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("test client");

        let calls_ref = calls.clone();
        let forgot_ref = forgot.clone();
        let err = fetch_status_with(
            &client,
            &base,
            None,
            move || {
                calls_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                async { Ok("j1.secret.device-token".to_string()) }
            },
            move || {
                forgot_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            },
        )
        .await
        .expect_err("second 401 must fail");

        handle.join().expect("server thread");
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(forgot.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert!(!err.to_string().contains("j1.secret.device-token"));
    }

    /// Live: registers this PC (token in the credential store), then one
    /// short chat turn and a web search through the deployed Worker.
    #[test]
    #[ignore]
    fn live_cloud_chat() {
        use crate::ai::types::{ChatMessage, Role};
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client =
            crate::ai::OpenAiCompatible::new(API.into(), None, "deepseek-flash".into(), false, 0.3);
        assert!(client.supports_web());
        let cancel = tokio_util::sync::CancellationToken::new();
        let msgs = [ChatMessage::text(
            Role::User,
            "Ответь одним словом: столица Казахстана?",
        )];
        let done = rt
            .block_on(client.complete(&msgs, &[], &cancel, Some(20), |_| {}))
            .expect("chat");
        println!(
            "reply={:?} usage={:?}",
            done.message.joined_text(),
            done.usage
        );
        let found = rt.block_on(client.deepseek_tool(
            "search",
            serde_json::json!({"query":"Astana weather"}),
            &cancel,
        ));
        println!("search ok={}", found.is_ok());
    }
}
