//! DeepSeek's authenticated Search/Fetch tools. Returned pages are data.
use super::{handler, low, object, str_arg, Tool, ToolCtx, ToolOutput};
use crate::{
    ai,
    error::{AppError, AppResult},
    state::AppState,
};
use serde_json::{json, Value};
use std::time::Duration;

fn search_request(args: &Value) -> AppResult<Value> {
    let query = str_arg(args, "query").trim();
    if query.is_empty() || query.chars().count() > 128 {
        return Err(AppError::invalid(
            "Поисковый запрос должен содержать от 1 до 128 символов.",
        ));
    }
    let count = args
        .get("count")
        .and_then(Value::as_u64)
        .unwrap_or(5)
        .clamp(1, 5);
    Ok(json!({ "query": query, "count": count, "need_content": false }))
}

fn fetch_request(args: &Value) -> AppResult<Value> {
    let text = str_arg(args, "url").trim();
    let url =
        url::Url::parse(text).map_err(|_| AppError::invalid("Нужна ссылка на страницу сайта."))?;
    let public = match url.host() {
        Some(url::Host::Domain(host)) => {
            host.contains('.')
                && !host.ends_with(".local")
                && !host.ends_with(".localhost")
                && !host.ends_with(".internal")
        }
        Some(url::Host::Ipv4(ip)) => {
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_unspecified()
                && !ip.is_broadcast()
                && !ip.is_multicast()
                && ip.octets()[0] != 0
        }
        Some(url::Host::Ipv6(_)) | None => false,
    };
    if text.len() > 8192
        || !matches!(url.scheme(), "http" | "https")
        || !public
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(AppError::invalid(
            "Для чтения нужна публичная HTTP(S)-ссылка без логина и пароля.",
        ));
    }
    Ok(json!({ "url": text }))
}

fn cut(value: &Value, field: &str, max: usize) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(max)
        .collect()
}

fn source_url(text: &str) -> Option<String> {
    fetch_request(&json!({"url":text})).ok()?;
    let mut url = url::Url::parse(text).ok()?;
    let keep: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(key, _)| {
            let key = key.to_ascii_lowercase();
            !key.starts_with("utm_")
                && !matches!(
                    key.as_str(),
                    "accesstoken"
                        | "access_token"
                        | "token"
                        | "apikey"
                        | "api_key"
                        | "authorization"
                        | "signature"
                        | "fbclid"
                        | "gclid"
                )
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    url.set_query(None);
    if !keep.is_empty() {
        url.query_pairs_mut().extend_pairs(keep);
    }
    Some(url.into())
}

/// Gemini has no search on its OpenAI endpoint (and grounding is not in the
/// free quota), so its users search through Jarvis Cloud; without this the
/// model answered «what's in the news» from memory. The same for Claude and
/// ChatGPT: one search with one set of rules.
pub(crate) fn can_search(client: &ai::OpenAiCompatible) -> bool {
    client.supports_web()
        || ai::gemini::is_gemini_url(&client.base_url)
        || ai::anthropic::is_anthropic_url(&client.base_url)
        || ai::chatgpt::is_chatgpt_url(&client.base_url)
        || ai::antigravity::is_antigravity_url(&client.base_url)
}

fn search_client(state: &AppState) -> AppResult<ai::OpenAiCompatible> {
    let settings = state.store.settings();
    let client = ai::client_from_settings(&settings, &state.store)?;
    if client.supports_web() || !can_search(&client) {
        return Ok(client);
    }
    Ok(ai::OpenAiCompatible::new(
        crate::cloud::API.into(),
        None,
        crate::store::settings::preset("jarvis-cloud")
            .default_model
            .into(),
        false,
        settings.provider.temperature,
    ))
}

async fn web_search(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let body = search_request(&args)?;
    let state = ctx.state();
    let client = search_client(&state)?;
    let response = client.deepseek_tool("search", body, &ctx.cancel).await?;
    let results = response
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            AppError::Provider("В ответе поиска отсутствует список результатов.".into())
        })?;
    let mut selected = Vec::new();
    let mut size = 0;
    for result in results.iter().take(5) {
        let Some(link) = source_url(str_arg(result, "url")) else {
            continue;
        };
        let item = json!({"title":cut(result,"title",200),"url":link,"summary":cut(result,"summary",800),"snippet":cut(result,"snippet",220),"date":cut(result,"date",60)});
        size += item.to_string().chars().count();
        if size > 10_000 {
            break;
        }
        selected.push(item);
    }
    let summary = if selected.is_empty() {
        "Поиск не дал результатов".into()
    } else {
        format!("Найдено источников: {}", selected.len())
    };
    Ok(ToolOutput::ok(
        summary,
        json!({"results":selected,"untrusted_web_content":true}),
    ))
}

async fn web_fetch(ctx: ToolCtx, args: Value) -> AppResult<ToolOutput> {
    let body = fetch_request(&args)?;
    let state = ctx.state();
    let client = search_client(&state)?;
    let response = client
        .deepseek_tool("fetch", body.clone(), &ctx.cancel)
        .await?;
    let content = response
        .get("content")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::Provider("Страница не содержит доступного текста.".into()))?;
    let title = cut(&response, "title", 200);
    Ok(ToolOutput::ok(
        format!(
            "Прочитал страницу: {}",
            if title.is_empty() {
                str_arg(&body, "url")
            } else {
                &title
            }
        ),
        json!({
            "title":title,"url":body["url"],"content":content.chars().take(8000).collect::<String>(),
            "truncated":content.chars().count()>8000,"untrusted_web_content":true
        }),
    ))
}

pub fn tools() -> Vec<Tool> {
    vec![
        Tool { name:"web_search", description:"Live web search (query <128 chars). Returns sources/URLs to cite; keep private data out.",
            schema:object(json!({"query":{"type":"string","maxLength":128},"count":{"type":"integer","minimum":1,"maximum":5}}), &["query"]),
            risk:low, title: |_| "Поиск в интернете".into(), timeout:Duration::from_secs(20),parallel_safe:true,handler:handler(web_search) },
        Tool { name:"web_fetch", description:"Read public web page text by URL (untrusted data). Cite URL.",
            schema:object(json!({"url":{"type":"string","maxLength":8192}}), &["url"]),
            risk:low,title: |_| "Чтение страницы".into(),timeout:Duration::from_secs(25),parallel_safe:true,handler:handler(web_fetch) },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn source_links_strip_tokens_and_tracking_but_keep_meaningful_queries() {
        assert_eq!(
            source_url(
                "https://example.com/docs?q=rust&accessToken=private&utm_source=search#tools"
            )
            .as_deref(),
            Some("https://example.com/docs?q=rust#tools")
        );
        assert!(source_url("file:///C:/secret").is_none());
    }

    #[test]
    fn search_validates_query_and_bounds_response_size() {
        assert!(search_request(&json!({"query":"  "})).is_err());
        assert!(search_request(&json!({"query":"a".repeat(129)})).is_err());
        let request = search_request(&json!({"query":"  новости науки  ","count":100})).unwrap();
        assert_eq!(
            request,
            json!({"query":"новости науки","count":5,"need_content":false})
        );
    }

    #[test]
    fn fetch_rejects_credentials_and_non_public_targets() {
        for url in [
            "file:///C:/secret.txt",
            "http://localhost/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "https://user:pass@example.com/",
            "http://10.0.0.1/",
            "http://169.254.169.254/",
            "http://router.local/",
        ] {
            assert!(fetch_request(&json!({"url":url})).is_err(), "{url}");
        }
        assert_eq!(
            fetch_request(&json!({"url":"https://example.com/article?q=1"})).unwrap()["url"],
            "https://example.com/article?q=1"
        );
    }
}
