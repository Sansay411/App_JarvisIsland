//! Safe HTTPS fetcher for installing `SKILL.md` files from public URLs
//! (including GitHub blob/tree/repo links converted to `raw.githubusercontent.com`).
//!
//! Enforces HTTPS-only public-host validation, DNS resolution and socket-address
//! pinning on every hop (including redirects), text-only content checks, and the
//! 64 KB download cap.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use url::{Host, Url};

use crate::error::{AppError, AppResult};

pub const MAX_FETCH_BYTES: usize = 64 * 1024;
const MAX_URL_LEN: usize = 2048;
const MAX_REDIRECTS: usize = 5;
const FETCH_TIMEOUT: Duration = Duration::from_secs(15);
const UA: &str = concat!("JARVIS/", env!("CARGO_PKG_VERSION"));
const TRUSTED_GITHUB_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "gist.github.com",
    "gist.githubusercontent.com",
];

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let oct = ip.octets();
    let cgnat = oct[0] == 100 && (oct[1] & 0b1100_0000) == 64; // 100.64.0.0/10
    let ietf_protocol = oct[0] == 192 && oct[1] == 0 && oct[2] == 0; // 192.0.0.0/24
    let benchmarking = oct[0] == 198 && (oct[1] & 0b1111_1110) == 18; // 198.18.0.0/15
    let reserved = oct[0] >= 240; // 240.0.0.0/4 (includes 255.255.255.255)
    !ip.is_private()
        && !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !ip.is_broadcast()
        && !ip.is_multicast()
        && !ip.is_documentation()
        && !cgnat
        && !ietf_protocol
        && !benchmarking
        && !reserved
        && oct[0] != 0
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_ipv4(v4);
    }
    let seg = ip.segments();
    // Require global unicast 2000::/3 (excludes ::, ::1, ::/96, fc00::/7, fe80::/10, fec0::/10, ff00::/8, 100::/64).
    let global_unicast = (seg[0] & 0xe000) == 0x2000;
    let documentation =
        (seg[0] == 0x2001 && seg[1] == 0x0db8) || (seg[0] == 0x3fff && (seg[1] & 0xf000) == 0x0000);
    let benchmarking = seg[0] == 0x2001 && seg[1] == 0x0002 && seg[2] == 0;
    let orchid = seg[0] == 0x2001 && (seg[1] & 0xfff0) == 0x0010;
    global_unicast
        && !ip.is_loopback()
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !documentation
        && !benchmarking
        && !orchid
}

/// Returns `true` only if `ip` is a globally routable public IPv4 or IPv6 address.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => is_public_ipv6(v6),
    }
}

fn normalized_host(url: &Url) -> Option<String> {
    url.host_str()
        .map(|h| h.trim_end_matches('.').to_ascii_lowercase())
}

/// Returns `true` if `raw` is a valid public HTTPS URL targeting an allowlisted GitHub host.
pub fn is_trusted_github_url(raw: &str) -> bool {
    let Ok(url) = validate_public_url(raw) else {
        return false;
    };
    let Some(host) = normalized_host(&url) else {
        return false;
    };
    TRUSTED_GITHUB_HOSTS.contains(&host.as_str())
}

/// Validate that a URL is a public HTTPS target without embedded credentials.
pub fn validate_public_url(raw: &str) -> AppResult<Url> {
    let text = raw.trim();
    if text.is_empty() || text.len() > MAX_URL_LEN {
        return Err(AppError::invalid(
            "Укажите корректную HTTPS-ссылку на SKILL.md",
        ));
    }
    let url = Url::parse(text).map_err(|_| AppError::invalid("Некорректная ссылка на навык"))?;
    let public = match url.host() {
        Some(Host::Domain(host)) => {
            let h = host.trim_end_matches('.').to_ascii_lowercase();
            !h.is_empty()
                && h.contains('.')
                && !h.ends_with(".local")
                && !h.ends_with(".localhost")
                && !h.ends_with(".internal")
                && h != "localhost"
        }
        Some(Host::Ipv4(ip)) => is_public_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_public_ip(IpAddr::V6(ip)),
        None => false,
    };
    if url.scheme() != "https" || !public || !url.username().is_empty() || url.password().is_some()
    {
        return Err(AppError::invalid(
            "Поддерживаются только публичные HTTPS-ссылки без логина и пароля",
        ));
    }
    Ok(url)
}

/// Convert a GitHub file/folder/repo link or raw URL into candidate raw text URLs.
pub fn resolve_skill_urls(raw: &str) -> AppResult<Vec<String>> {
    let url = validate_public_url(raw)?;
    let host = normalized_host(&url).unwrap_or_default();
    let segs: Vec<&str> = url
        .path_segments()
        .map(|it| it.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();

    if host == "github.com" || host == "www.github.com" {
        if segs.len() < 2 {
            return Err(AppError::invalid(
                "Укажите ссылку на файл SKILL.md или папку в репозитории GitHub",
            ));
        }
        let owner = segs[0];
        let repo = segs[1].trim_end_matches(".git");
        if segs.len() == 2 {
            return Ok(vec![
                format!("https://raw.githubusercontent.com/{owner}/{repo}/main/SKILL.md"),
                format!("https://raw.githubusercontent.com/{owner}/{repo}/master/SKILL.md"),
            ]);
        }
        match segs[2] {
            "blob" | "raw" => {
                if segs.len() < 5 {
                    return Err(AppError::invalid("Ссылка GitHub должна указывать на файл"));
                }
                let branch = segs[3];
                let rest = segs[4..].join("/");
                return Ok(vec![format!(
                    "https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{rest}"
                )]);
            }
            "tree" => {
                if segs.len() < 4 {
                    return Err(AppError::invalid(
                        "Ссылка GitHub должна указывать на ветку или папку",
                    ));
                }
                let branch = segs[3];
                let rest = if segs.len() > 4 {
                    format!("{}/SKILL.md", segs[4..].join("/"))
                } else {
                    "SKILL.md".to_string()
                };
                return Ok(vec![format!(
                    "https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{rest}"
                )]);
            }
            _ => {
                return Err(AppError::invalid(
                    "Поддерживаются ссылки GitHub на файл (blob), папку (tree) или репозиторий",
                ));
            }
        }
    }

    if host == "raw.githubusercontent.com" {
        if segs.len() < 4 {
            return Err(AppError::invalid("Неполная raw-ссылка GitHub"));
        }
        let last = segs.last().copied().unwrap_or("");
        if last.contains('.') {
            return Ok(vec![url.to_string()]);
        }
        let base = url.to_string();
        return Ok(vec![format!("{}/SKILL.md", base.trim_end_matches('/'))]);
    }

    if host == "gist.github.com" && segs.len() >= 2 {
        return Ok(vec![format!(
            "https://gist.githubusercontent.com/{}/{}/raw",
            segs[0], segs[1]
        )]);
    }

    Ok(vec![url.to_string()])
}

/// Ensure downloaded bytes are plain text / Markdown within the 64 KB limit.
pub fn validate_text_payload(content_type: Option<&str>, bytes: &[u8]) -> AppResult<String> {
    if bytes.is_empty() {
        return Err(AppError::invalid("Файл по ссылке пуст"));
    }
    if bytes.len() > MAX_FETCH_BYTES {
        return Err(AppError::invalid(format!(
            "Файл слишком большой (лимит {} КБ)",
            MAX_FETCH_BYTES / 1024
        )));
    }
    if let Some(ct) = content_type {
        let mime = ct
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let allowed = mime.is_empty()
            || mime == "text/plain"
            || mime == "text/markdown"
            || mime == "text/x-markdown"
            || mime == "application/x-markdown";
        if !allowed {
            return Err(AppError::invalid(format!(
                "Ожидается текстовый файл Markdown, получен тип «{mime}»"
            )));
        }
    }
    if bytes.contains(&0) {
        return Err(AppError::invalid(
            "Файл не похож на текст (обнаружены бинарные данные)",
        ));
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|_| AppError::invalid("Файл должен быть в кодировке UTF-8"))?;
    let head = text.trim_start_matches('\u{feff}').trim_start();
    let lower_head: String = head
        .chars()
        .take(32)
        .collect::<String>()
        .to_ascii_lowercase();
    if lower_head.starts_with("<!doctype html") || lower_head.starts_with("<html") {
        return Err(AppError::invalid(
            "По ссылке открылась HTML-страница вместо текста SKILL.md",
        ));
    }
    Ok(text.to_string())
}

/// Resolve all socket addresses for `url` and verify every returned IP is public.
/// Rejects empty DNS results and fails closed if any A or AAAA record is non-public
/// to prevent dual-stack fallback bypasses.
async fn resolve_public_addrs(url: &Url, cancel: &CancellationToken) -> AppResult<Vec<SocketAddr>> {
    let port = url
        .port_or_known_default()
        .ok_or_else(|| AppError::invalid("Не удалось определить порт ссылки"))?;
    match url.host() {
        Some(Host::Ipv4(ip)) => {
            if !is_public_ip(IpAddr::V4(ip)) {
                return Err(AppError::invalid(
                    "Адрес сервера ведёт на непубличный IP и заблокирован",
                ));
            }
            Ok(vec![SocketAddr::new(IpAddr::V4(ip), port)])
        }
        Some(Host::Ipv6(ip)) => {
            if !is_public_ip(IpAddr::V6(ip)) {
                return Err(AppError::invalid(
                    "Адрес сервера ведёт на непубличный IP и заблокирован",
                ));
            }
            Ok(vec![SocketAddr::new(IpAddr::V6(ip), port)])
        }
        Some(Host::Domain(domain)) => {
            let lookup =
                tokio::time::timeout(FETCH_TIMEOUT, tokio::net::lookup_host((domain, port)));
            let resolved = tokio::select! {
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
                r = lookup => match r {
                    Ok(Ok(iter)) => iter.collect::<Vec<SocketAddr>>(),
                    Ok(Err(e)) => {
                        return Err(AppError::Network(format!(
                            "Не удалось разрешить адрес сервера: {e}"
                        )));
                    }
                    Err(_) => {
                        return Err(AppError::Timeout("Сервер не ответил вовремя".into()));
                    }
                },
            };
            if resolved.is_empty() {
                return Err(AppError::Network(
                    "Не удалось разрешить адрес сервера".into(),
                ));
            }
            if resolved.iter().any(|addr| !is_public_ip(addr.ip())) {
                return Err(AppError::invalid(
                    "Адрес сервера ведёт на непубличный IP и заблокирован",
                ));
            }
            Ok(resolved)
        }
        None => Err(AppError::invalid("Некорректная ссылка на навык")),
    }
}

/// Issue a GET request pinned to `initial_addrs` and manually follow up to `MAX_REDIRECTS`
/// `3xx` redirects, re-running `validate_public_url` and `resolve_public_addrs` on every hop.
async fn fetch_with_pinned_redirects(
    initial_url: Url,
    initial_addrs: Vec<SocketAddr>,
    cancel: &CancellationToken,
) -> AppResult<(Url, reqwest::Response)> {
    let mut current_url = initial_url;
    let mut current_addrs = initial_addrs;
    let mut redirects = 0usize;

    loop {
        let mut builder = reqwest::Client::builder()
            .timeout(FETCH_TIMEOUT)
            .user_agent(UA)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy();
        if let Some(Host::Domain(domain)) = current_url.host() {
            builder = builder.resolve_to_addrs(domain, &current_addrs);
        }
        let client = builder.build()?;
        let req = client
            .get(current_url.clone())
            .header(
                reqwest::header::ACCEPT,
                "text/plain, text/markdown;q=0.9, */*;q=0.1",
            )
            .send();
        let resp = tokio::select! {
            _ = cancel.cancelled() => return Err(AppError::Cancelled),
            r = req => r?,
        };

        if resp.status().is_redirection() {
            if redirects >= MAX_REDIRECTS {
                return Err(AppError::Network(
                    "Слишком много перенаправлений при загрузке навыка".into(),
                ));
            }
            let location = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    AppError::Network("Сервер вернул перенаправление без заголовка Location".into())
                })?;
            let next_raw = current_url
                .join(location)
                .map_err(|_| AppError::invalid("Некорректный адрес перенаправления"))?;
            let next_url = validate_public_url(next_raw.as_str())?;
            let next_addrs = resolve_public_addrs(&next_url, cancel).await?;
            current_url = next_url;
            current_addrs = next_addrs;
            redirects += 1;
            continue;
        }

        return Ok((current_url, resp));
    }
}

/// Download a `SKILL.md` text file from a public HTTPS URL. Returns `(resolved_url, text)`.
pub async fn fetch_skill_text(
    input_url: &str,
    cancel: &CancellationToken,
) -> AppResult<(String, String)> {
    let candidates = resolve_skill_urls(input_url)?;

    let mut last_err: Option<AppError> = None;
    for (idx, candidate) in candidates.iter().enumerate() {
        let candidate_url = validate_public_url(candidate)?;
        let addrs = match resolve_public_addrs(&candidate_url, cancel).await {
            Ok(a) => a,
            Err(e @ AppError::Cancelled) | Err(e @ AppError::InvalidInput(_)) => return Err(e),
            Err(e) => {
                last_err = Some(e);
                continue;
            }
        };
        let (final_url, mut resp) =
            match fetch_with_pinned_redirects(candidate_url, addrs, cancel).await {
                Ok(pair) => pair,
                Err(e @ AppError::Cancelled) | Err(e @ AppError::InvalidInput(_)) => return Err(e),
                Err(e) => {
                    last_err = Some(e);
                    continue;
                }
            };

        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND && idx + 1 < candidates.len() {
            last_err = Some(AppError::not_found(
                "Файл SKILL.md по этой ссылке не найден (404)",
            ));
            continue;
        }
        if !status.is_success() {
            return Err(AppError::Network(format!(
                "Не удалось загрузить навык (HTTP {})",
                status.as_u16()
            )));
        }

        if let Some(len) = resp.content_length() {
            if len as usize > MAX_FETCH_BYTES {
                return Err(AppError::invalid(format!(
                    "Файл слишком большой (лимит {} КБ)",
                    MAX_FETCH_BYTES / 1024
                )));
            }
        }

        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let mut buf = Vec::new();
        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => return Err(AppError::Cancelled),
                c = resp.chunk() => c?,
            };
            let Some(bytes) = chunk else { break };
            if buf.len() + bytes.len() > MAX_FETCH_BYTES {
                return Err(AppError::invalid(format!(
                    "Файл слишком большой (лимит {} КБ)",
                    MAX_FETCH_BYTES / 1024
                )));
            }
            buf.extend_from_slice(&bytes);
        }

        let text = validate_text_payload(content_type.as_deref(), &buf)?;
        return Ok((final_url.to_string(), text));
    }

    Err(last_err.unwrap_or_else(|| AppError::Network("Не удалось загрузить файл навыка".into())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn converts_github_blob_raw_tree_and_repo_urls() {
        assert_eq!(
            resolve_skill_urls("https://github.com/acme/tools/blob/main/skills/report/SKILL.md")
                .unwrap(),
            vec!["https://raw.githubusercontent.com/acme/tools/main/skills/report/SKILL.md"]
        );
        assert_eq!(
            resolve_skill_urls("https://github.com/acme/tools/raw/dev/SKILL.md").unwrap(),
            vec!["https://raw.githubusercontent.com/acme/tools/dev/SKILL.md"]
        );
        assert_eq!(
            resolve_skill_urls("https://github.com/acme/tools/tree/main/skills/report").unwrap(),
            vec!["https://raw.githubusercontent.com/acme/tools/main/skills/report/SKILL.md"]
        );
        assert_eq!(
            resolve_skill_urls("https://github.com/acme/tools/tree/main").unwrap(),
            vec!["https://raw.githubusercontent.com/acme/tools/main/SKILL.md"]
        );
        assert_eq!(
            resolve_skill_urls("https://github.com/acme/tools").unwrap(),
            vec![
                "https://raw.githubusercontent.com/acme/tools/main/SKILL.md",
                "https://raw.githubusercontent.com/acme/tools/master/SKILL.md",
            ]
        );
        assert_eq!(
            resolve_skill_urls(
                "https://raw.githubusercontent.com/acme/tools/main/skills/report/SKILL.md"
            )
            .unwrap(),
            vec!["https://raw.githubusercontent.com/acme/tools/main/skills/report/SKILL.md"]
        );
        assert_eq!(
            resolve_skill_urls("https://raw.githubusercontent.com/acme/tools/main/skills/report")
                .unwrap(),
            vec!["https://raw.githubusercontent.com/acme/tools/main/skills/report/SKILL.md"]
        );
    }

    #[test]
    fn rejects_private_local_cleartext_trailing_dot_and_credential_urls() {
        for bad in [
            "",
            "file:///C:/Windows/win.ini",
            "http://github.com/acme/tools/blob/main/SKILL.md",
            "http://example.com/SKILL.md",
            "http://localhost/SKILL.md",
            "https://localhost/SKILL.md",
            "https://localhost./SKILL.md",
            "https://foo.localhost./SKILL.md",
            "https://printer.local./SKILL.md",
            "https://service.internal./SKILL.md",
            "http://127.0.0.1/SKILL.md",
            "https://127.0.0.1/SKILL.md",
            "https://10.0.0.5/SKILL.md",
            "https://192.168.1.1/SKILL.md",
            "https://169.254.169.254/latest",
            "https://100.64.0.1/SKILL.md",
            "https://[::1]/SKILL.md",
            "https://[::ffff:127.0.0.1]/SKILL.md",
            "https://[fc00::1]/SKILL.md",
            "https://[fe80::1]/SKILL.md",
            "http://printer.local/SKILL.md",
            "https://user:pass@github.com/a/b/blob/main/SKILL.md",
        ] {
            assert!(resolve_skill_urls(bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn validates_public_ip_ranges_v4_and_v6() {
        for private_or_reserved in [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "100.64.0.1",
            "100.127.255.254",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.0.0.1",
            "192.0.2.1",
            "192.168.1.1",
            "198.18.0.1",
            "198.19.255.254",
            "198.51.100.1",
            "203.0.113.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:100.64.0.1",
            "::ffff:169.254.169.254",
            "::ffff:192.168.1.1",
            "fc00::1",
            "fd12:3456:789a::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "2001:2::1",
            "100::1",
        ] {
            let ip: IpAddr = private_or_reserved.parse().unwrap();
            assert!(
                !is_public_ip(ip),
                "expected non-public: {private_or_reserved}"
            );
        }

        for public in [
            "1.1.1.1",
            "8.8.8.8",
            "100.63.255.255",
            "100.128.0.1",
            "140.82.121.4",
            "185.199.108.133",
            "198.20.0.1",
            "2606:4700:4700::1111",
            "2001:4860:4860::8888",
            "::ffff:8.8.8.8",
        ] {
            let ip: IpAddr = public.parse().unwrap();
            assert!(is_public_ip(ip), "expected public: {public}");
        }
    }

    #[test]
    fn identifies_trusted_github_urls() {
        for trusted in [
            "https://github.com/acme/tools",
            "https://github.com./acme/tools",
            "https://raw.githubusercontent.com/acme/tools/main/SKILL.md",
            "https://gist.github.com/acme/123456",
            "https://gist.githubusercontent.com/acme/123456/raw",
        ] {
            assert!(
                is_trusted_github_url(trusted),
                "expected trusted: {trusted}"
            );
        }

        for untrusted in [
            "http://github.com/acme/tools",
            "https://example.com/SKILL.md",
            "https://github.com.evil.example/acme/tools",
            "https://user:pass@github.com/acme/tools",
            "https://localhost./SKILL.md",
        ] {
            assert!(
                !is_trusted_github_url(untrusted),
                "expected untrusted: {untrusted}"
            );
        }
    }

    #[tokio::test]
    async fn resolve_public_addrs_rejects_loopback_dns() {
        let url = Url::parse("https://localhost/SKILL.md").unwrap();
        let cancel = CancellationToken::new();
        let err = resolve_public_addrs(&url, &cancel).await.unwrap_err();
        assert!(
            matches!(err, AppError::InvalidInput(_)),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn blocks_redirect_to_private_ip_from_local_server() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };

        let secret_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let secret_port = secret_listener.local_addr().unwrap().port();
        let secret_hit = Arc::new(AtomicBool::new(false));
        let secret_hit_flag = secret_hit.clone();
        let secret_task = tokio::spawn(async move {
            if let Ok((_stream, _)) = secret_listener.accept().await {
                secret_hit_flag.store(true, Ordering::SeqCst);
            }
        });

        let targets = [
            format!("https://127.0.0.1:{secret_port}/secret"),
            format!("http://127.0.0.1:{secret_port}/secret"),
            "https://169.254.169.254/latest/meta-data/".to_string(),
            "https://localhost./SKILL.md".to_string(),
            "https://[::ffff:127.0.0.1]/SKILL.md".to_string(),
        ];

        for location in targets {
            let redirect_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let redirect_addr = redirect_listener.local_addr().unwrap();
            let loc_header = location.clone();
            let server_task = tokio::spawn(async move {
                if let Ok((mut stream, _)) = redirect_listener.accept().await {
                    let mut req_buf = [0u8; 1024];
                    let _ = stream.read(&mut req_buf).await;
                    let response = format!(
                        "HTTP/1.1 302 Found\r\nLocation: {loc_header}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = stream.write_all(response.as_bytes()).await;
                }
            });

            // Hop 0 uses a non-existent domain pinned to our local test listener via resolve_to_addrs,
            // proving both socket-address pinning and redirect validation on hop 1.
            let initial_url = Url::parse(&format!(
                "http://example.invalid:{}/SKILL.md",
                redirect_addr.port()
            ))
            .unwrap();
            let cancel = CancellationToken::new();
            let err = fetch_with_pinned_redirects(initial_url, vec![redirect_addr], &cancel)
                .await
                .unwrap_err();
            assert!(
                matches!(err, AppError::InvalidInput(_)),
                "expected InvalidInput blocking redirect to {location}, got {err:?}"
            );
            let _ = server_task.await;
        }

        secret_task.abort();
        assert!(
            !secret_hit.load(Ordering::SeqCst),
            "redirect target should never be contacted"
        );
    }

    #[test]
    fn validates_text_payload_and_size_cap() {
        assert!(
            validate_text_payload(Some("text/plain; charset=utf-8"), b"# Skill\nSteps").is_ok()
        );
        assert!(
            validate_text_payload(Some("text/markdown"), b"---\nname: Test\n---\nBody").is_ok()
        );
        assert!(validate_text_payload(Some("text/html"), b"<html>nope</html>").is_err());
        assert!(
            validate_text_payload(Some("text/plain"), b"<!DOCTYPE html><html></html>").is_err()
        );
        assert!(validate_text_payload(Some("image/png"), b"\x89PNG").is_err());
        assert!(validate_text_payload(None, b"abc\0def").is_err());
        assert!(
            validate_text_payload(Some("text/plain"), &vec![b'a'; MAX_FETCH_BYTES + 1]).is_err()
        );
    }
}
