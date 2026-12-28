//! Google Calendar, both ways. The user brings their own OAuth client
//! («Desktop app» in Google Cloud Console); JARVIS signs in through the
//! system browser with PKCE and a one-shot loopback listener on 127.0.0.1,
//! keeps the refresh token in the system key store and syncs the primary
//! calendar: local changes go up at once, Google's come down every few
//! minutes over a window of five weeks back and four months ahead.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use chrono::{DateTime, Duration as CDur, Local, NaiveDate, TimeZone};
use futures_util::stream::{self, StreamExt};
use parking_lot::Mutex;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::Emitter;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::{
    category_color, color_by_id, color_id, parse_when, today, CalEvent, Planner, When, EVT_CHANGED,
};
use crate::error::{AppError, AppResult};
use crate::store::secrets;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const REVOKE_URL: &str = "https://oauth2.googleapis.com/revoke";
const API: &str = "https://www.googleapis.com/calendar/v3/";
const SCOPES: &str = "openid email https://www.googleapis.com/auth/calendar.events";
pub const EVT_SYNC: &str = "planner:sync";
const KV_ACCOUNT: &str = "google_account";
const KV_LAST_SYNC: &str = "google_last_sync";
const FORM: &str = "application/x-www-form-urlencoded";
/// Days of the calendar mirrored before and after today.
const BACK_DAYS: i64 = 35;
const AHEAD_DAYS: i64 = 120;
/// Maximum concurrent push requests in flight against Google Calendar.
const PUSH_CONCURRENCY: usize = 8;

const FILTER_DELETE: &str = "deleted = 1 AND sync_state = 'delete' AND google_id IS NOT NULL AND (sync_state != '' OR google_id IS NULL)";
const FILTER_INSERT: &str =
    "deleted = 0 AND google_id IS NULL AND (sync_state != '' OR google_id IS NULL)";
const FILTER_PATCH: &str = "deleted = 0 AND sync_state = 'push' AND google_id IS NOT NULL AND (sync_state != '' OR google_id IS NULL)";

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub connected: bool,
    pub account: String,
    pub client_id: String,
    pub has_secret: bool,
    pub syncing: bool,
    pub connecting: bool,
    pub last_sync: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
struct RunState {
    syncing: bool,
    error: Option<String>,
    connect: Option<CancellationToken>,
}

struct LocalEventRow {
    id: String,
    sync_state: String,
    deleted: i64,
    title: String,
    notes: String,
    location: String,
    start_at: String,
    end_at: String,
    all_day: bool,
    color: String,
    category: String,
    done: bool,
}

#[derive(Default)]
pub struct Google {
    access: Mutex<Option<(String, Instant)>>,
    state: Mutex<RunState>,
    notify: Notify,
    sync_lock: tokio::sync::Mutex<()>,
}

impl Google {
    /// A local change happened: sync soon (the loop debounces).
    pub fn poke(&self) {
        self.notify.notify_one();
    }

    fn set_error(&self, e: Option<String>) {
        self.state.lock().error = e;
    }
}

fn http() -> reqwest::Client {
    crate::ai::openai::http_client()
}

fn form(pairs: &[(&str, &str)]) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        s.append_pair(k, v);
    }
    s.finish()
}

fn client_id(planner: &Planner) -> String {
    planner
        .store()
        .settings()
        .planner
        .google_client_id
        .trim()
        .to_string()
}

pub fn connected(planner: &Planner) -> bool {
    !client_id(planner).is_empty() && secrets::exists(secrets::GOOGLE_REFRESH_TOKEN)
}

pub fn status(planner: &Planner) -> SyncStatus {
    let st = planner.google.state.lock();
    SyncStatus {
        connected: connected(planner),
        account: planner.store().kv_get(KV_ACCOUNT).unwrap_or_default(),
        client_id: client_id(planner),
        has_secret: secrets::exists(secrets::GOOGLE_CLIENT_SECRET),
        syncing: st.syncing,
        connecting: st.connect.is_some(),
        last_sync: planner
            .store()
            .kv_get(KV_LAST_SYNC)
            .filter(|s| !s.is_empty()),
        error: st.error.clone(),
    }
}

fn emit_status(planner: &Planner) {
    if let Some(app) = planner.app() {
        let _ = app.emit(EVT_SYNC, status(planner));
    }
}

// ---------- sign-in ----------

fn page(ok: bool, text: &str) -> String {
    let title = if ok {
        "Готово"
    } else {
        "Не получилось"
    };
    format!(
        "<!doctype html><html lang=\"ru\"><meta charset=\"utf-8\"><title>Джарвис — {title}</title>\
<style>body{{margin:0;height:100vh;display:grid;place-items:center;background:#f3f4f6;color:#16161a;\
font:16px/1.5 'Segoe UI Variable Text','Segoe UI',sans-serif}}main{{text-align:center;max-width:440px}}\
.m{{display:inline-flex;gap:5px;align-items:center;justify-content:center;width:64px;height:34px;border-radius:99px;background:#0b0b0d}}\
.m i{{width:6px;height:16px;border-radius:6px;background:#ffb23f;box-shadow:0 0 8px rgba(255,178,63,.8)}}\
h1{{font-size:30px;font-weight:640;letter-spacing:-.03em;margin:22px 0 8px}}p{{color:#4a4b52;margin:0}}</style>\
<main><span class=\"m\"><i></i><i></i></span><h1>{title}</h1><p>{text}</p></main></html>"
    )
}

async fn respond(sock: &mut tokio::net::TcpStream, status: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(head.as_bytes()).await;
    let _ = sock.write_all(body.as_bytes()).await;
    let _ = sock.shutdown().await;
}

/// Accept connections until Google redirects back with `code` (or `error`).
async fn wait_for_code(listener: tokio::net::TcpListener, state: &str) -> AppResult<String> {
    loop {
        let (mut sock, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let mut len = 0;
        while len < buf.len() {
            let n = sock.read(&mut buf[len..]).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            len += n;
            if buf[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let head = String::from_utf8_lossy(&buf[..len]).to_string();
        let path = head.split_whitespace().nth(1).unwrap_or("/").to_string();
        let Ok(url) = url::Url::parse(&format!("http://127.0.0.1{path}")) else {
            respond(&mut sock, "400 Bad Request", "").await;
            continue;
        };
        let get = |k: &str| {
            url.query_pairs()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.to_string())
        };
        if let Some(err) = get("error") {
            respond(
                &mut sock,
                "200 OK",
                &page(
                    false,
                    "Доступ к календарю не выдан. Вернитесь в Джарвис и попробуйте ещё раз.",
                ),
            )
            .await;
            return Err(AppError::PermissionDenied(if err == "access_denied" {
                "Вы отказали Джарвису в доступе к календарю".into()
            } else {
                format!("Google вернул ошибку: {err}")
            }));
        }
        let Some(code) = get("code") else {
            respond(&mut sock, "404 Not Found", "").await;
            continue;
        };
        if get("state").as_deref() != Some(state) {
            respond(
                &mut sock,
                "400 Bad Request",
                &page(false, "Ответ не от того входа. Начните подключение заново."),
            )
            .await;
            return Err(AppError::PermissionDenied(
                "Ответ Google не совпал с запросом входа".into(),
            ));
        }
        respond(
            &mut sock,
            "200 OK",
            &page(
                true,
                "Джарвис подключён к Google Календарю. Эту вкладку можно закрыть.",
            ),
        )
        .await;
        return Ok(code);
    }
}

/// The `email` claim of an ID token (shown in settings; not verified).
fn email_from_id_token(token: &str) -> Option<String> {
    let payload = token.split('.').nth(1)?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let v: Value = serde_json::from_slice(&raw).ok()?;
    v.get("email").and_then(Value::as_str).map(str::to_string)
}

/// Sign in through the browser. Replaces any sign-in already waiting.
pub async fn connect(
    planner: &Arc<Planner>,
    client_id_in: String,
    client_secret_in: String,
) -> AppResult<SyncStatus> {
    let id = client_id_in.trim().to_string();
    let id = if id.is_empty() {
        client_id(planner)
    } else {
        id
    };
    if !id.ends_with(".apps.googleusercontent.com") {
        return Err(AppError::invalid("Client ID выглядит как «…apps.googleusercontent.com» — скопируйте его из Google Cloud Console"));
    }
    let secret_in = client_secret_in.trim().to_string();
    if !secret_in.is_empty() {
        secrets::set(secrets::GOOGLE_CLIENT_SECRET, &secret_in)?;
    }
    let secret = secrets::get(secrets::GOOGLE_CLIENT_SECRET)?
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::invalid("Добавьте Client secret из Google Cloud Console"))?;
    {
        let mut s = planner.store().settings();
        if s.planner.google_client_id != id {
            s.planner.google_client_id = id.clone();
            planner.store().save_settings(&s)?;
            if let Some(app) = planner.app() {
                let _ = app.emit("settings:changed", ());
            }
        }
    }

    let cancel = CancellationToken::new();
    if let Some(old) = planner.google.state.lock().connect.replace(cancel.clone()) {
        old.cancel();
    }
    emit_status(planner);
    let res = sign_in(planner, &id, &secret, &cancel).await;
    {
        let mut st = planner.google.state.lock();
        // A newer sign-in (or «Отключить») cancelled ours and owns the slot.
        if !cancel.is_cancelled() {
            st.connect = None;
        }
        if let Err(e) = &res {
            if !matches!(e, AppError::Cancelled) {
                st.error = Some(e.to_string());
            }
        } else {
            st.error = None;
        }
    }
    emit_status(planner);
    res?;
    planner.google.poke();
    Ok(status(planner))
}

async fn sign_in(
    planner: &Arc<Planner>,
    id: &str,
    secret: &str,
    cancel: &CancellationToken,
) -> AppResult<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let verifier = format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(Sha256::digest(verifier.as_bytes()));
    let state = uuid::Uuid::new_v4().simple().to_string();
    let url = url::Url::parse_with_params(
        AUTH_URL,
        &[
            ("client_id", id),
            ("redirect_uri", redirect.as_str()),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", state.as_str()),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ],
    )
    .map_err(|e| AppError::internal(format!("Адрес входа: {e}")))?;
    let target = url.to_string();
    crate::platform::blocking(move || crate::platform::apps::shell_open(&target, None, None))
        .await?;

    let code = tokio::select! {
        _ = cancel.cancelled() => return Err(AppError::Cancelled),
        r = tokio::time::timeout(Duration::from_secs(300), wait_for_code(listener, &state)) => {
            r.map_err(|_| AppError::Timeout("Вход в Google не завершён за 5 минут — попробуйте ещё раз".into()))??
        }
    };

    let res = http()
        .post(TOKEN_URL)
        .header(reqwest::header::CONTENT_TYPE, FORM)
        .body(form(&[
            ("code", code.as_str()),
            ("client_id", id),
            ("client_secret", secret),
            ("redirect_uri", redirect.as_str()),
            ("grant_type", "authorization_code"),
            ("code_verifier", verifier.as_str()),
        ]))
        .timeout(Duration::from_secs(30))
        .send()
        .await?;
    let ok = res.status().is_success();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if !ok {
        let why = v
            .get("error_description")
            .or_else(|| v.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("неизвестная ошибка");
        return Err(AppError::Provider(format!("Google не выдал доступ: {why}")));
    }
    let refresh = v
        .get("refresh_token")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Provider("Google не прислал ключ обновления — удалите доступ Джарвиса в аккаунте Google и подключите заново".into()))?;
    secrets::set(secrets::GOOGLE_REFRESH_TOKEN, refresh)?;
    if let (Some(tok), Some(exp)) = (
        v.get("access_token").and_then(Value::as_str),
        v.get("expires_in").and_then(Value::as_u64),
    ) {
        *planner.google.access.lock() =
            Some((tok.to_string(), Instant::now() + Duration::from_secs(exp)));
    }
    let email = v
        .get("id_token")
        .and_then(Value::as_str)
        .and_then(email_from_id_token)
        .unwrap_or_default();
    let before = planner.store().kv_get(KV_ACCOUNT).unwrap_or_default();
    if !before.is_empty() && !email.is_empty() && before != email {
        forget_account(planner)?;
    }
    planner.store().kv_set(KV_ACCOUNT, &email)?;
    tracing::info!("google calendar connected");
    Ok(())
}

/// Another account: its events leave, ours are uploaded to the new one.
fn forget_account(planner: &Planner) -> AppResult<()> {
    planner.store().with_conn(|conn| {
        conn.execute_batch(
            "DELETE FROM planner_events WHERE origin = 'google' OR deleted = 1;
             UPDATE planner_events SET google_id = NULL, sync_state = '', recurring = 0;",
        )?;
        Ok(())
    })?;
    planner.store().kv_set(KV_LAST_SYNC, "")?;
    Ok(())
}

pub async fn disconnect(planner: &Arc<Planner>) -> AppResult<SyncStatus> {
    if let Some(token) = secrets::get(secrets::GOOGLE_REFRESH_TOKEN)? {
        // Best effort: the account page also lists and revokes the access.
        let _ = http()
            .post(REVOKE_URL)
            .header(reqwest::header::CONTENT_TYPE, FORM)
            .body(form(&[("token", token.as_str())]))
            .timeout(Duration::from_secs(10))
            .send()
            .await;
    }
    secrets::delete(secrets::GOOGLE_REFRESH_TOKEN)?;
    *planner.google.access.lock() = None;
    planner.google.set_error(None);
    if let Some(c) = planner.google.state.lock().connect.take() {
        c.cancel();
    }
    emit_status(planner);
    Ok(status(planner))
}

// ---------- API ----------

async fn access_token(planner: &Planner) -> AppResult<String> {
    if let Some((tok, exp)) = planner.google.access.lock().clone() {
        if exp > Instant::now() + Duration::from_secs(60) {
            return Ok(tok);
        }
    }
    let refresh = secrets::get(secrets::GOOGLE_REFRESH_TOKEN)?
        .ok_or_else(|| AppError::invalid("Google Календарь не подключён"))?;
    let secret = secrets::get(secrets::GOOGLE_CLIENT_SECRET)?.unwrap_or_default();
    let id = client_id(planner);
    let res = http()
        .post(TOKEN_URL)
        .header(reqwest::header::CONTENT_TYPE, FORM)
        .body(form(&[
            ("client_id", id.as_str()),
            ("client_secret", secret.as_str()),
            ("refresh_token", refresh.as_str()),
            ("grant_type", "refresh_token"),
        ]))
        .timeout(Duration::from_secs(30))
        .send()
        .await?;
    let ok = res.status().is_success();
    let v: Value = res.json().await.unwrap_or(Value::Null);
    if !ok {
        let err = v.get("error").and_then(Value::as_str).unwrap_or("");
        if err == "invalid_grant" {
            // Revoked, or a «Testing» project's token aged out (7 days).
            let _ = secrets::delete(secrets::GOOGLE_REFRESH_TOKEN);
            return Err(AppError::PermissionDenied("Google отозвал доступ. Подключите календарь заново (в режиме «Testing» доступ живёт 7 дней).".into()));
        }
        let why = v
            .get("error_description")
            .and_then(Value::as_str)
            .unwrap_or(err);
        return Err(AppError::Provider(format!("Google: {why}")));
    }
    let tok = v
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::Provider("Google не прислал ключ доступа".into()))?
        .to_string();
    let exp = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600);
    *planner.google.access.lock() = Some((tok.clone(), Instant::now() + Duration::from_secs(exp)));
    Ok(tok)
}

fn events_url_with_base(base: &str, calendar: &str, event: Option<&str>) -> url::Url {
    let mut u = url::Url::parse(base).expect("api base");
    {
        let mut seg = u.path_segments_mut().expect("http url");
        seg.pop_if_empty();
        seg.extend(["calendars", calendar, "events"]);
        if let Some(e) = event {
            seg.push(e);
        }
    }
    u
}

#[cfg(test)]
fn events_url(calendar: &str, event: Option<&str>) -> url::Url {
    events_url_with_base(API, calendar, event)
}

async fn call_with_token(
    planner: &Planner,
    token: &str,
    method: reqwest::Method,
    url: url::Url,
    body: Option<&Value>,
) -> AppResult<(u16, Value)> {
    let mut req = http()
        .request(method, url)
        .bearer_auth(token)
        .timeout(Duration::from_secs(30));
    if let Some(b) = body {
        req = req.json(b);
    }
    let res = req.send().await?;
    let code = res.status().as_u16();
    let v = res.json::<Value>().await.unwrap_or(Value::Null);
    if code == 401 {
        *planner.google.access.lock() = None;
    }
    if code == 429 || code >= 500 {
        return Err(AppError::Network(format!(
            "Google Календарь временно недоступен ({code})"
        )));
    }
    Ok((code, v))
}

fn api_error(code: u16, v: &Value) -> AppError {
    let msg = v
        .pointer("/error/message")
        .and_then(Value::as_str)
        .unwrap_or("ошибка");
    if code == 403 && msg.to_lowercase().contains("has not been used") {
        return AppError::Provider("В вашем проекте Google Cloud не включён Google Calendar API — включите его и повторите".into());
    }
    AppError::Provider(format!("Google Календарь ({code}): {msg}"))
}

fn rfc3339(local: &str) -> Option<String> {
    match parse_when(local)? {
        When::At(t) => Local
            .from_local_datetime(&t)
            .earliest()
            .map(|d| d.to_rfc3339()),
        When::Day(_) => None,
    }
}

/// Our event as a Google event resource.
pub fn to_google(e: &CalEvent) -> Value {
    let (start, end) = if e.all_day {
        (json!({ "date": e.start }), json!({ "date": e.end }))
    } else {
        (
            json!({ "dateTime": rfc3339(&e.start) }),
            json!({ "dateTime": rfc3339(&e.end) }),
        )
    };
    let mut v = json!({
        "summary": e.title,
        "description": e.notes,
        "location": e.location,
        "start": start,
        "end": end,
        "extendedProperties": { "private": { "jarvisCategory": e.category, "jarvisDone": if e.done { "1" } else { "0" } } },
    });
    // Events born in Google keep the calendar's colour unless recoloured.
    let color = if e.color.is_empty() && e.category != "google" {
        category_color(&e.category)
    } else {
        e.color.as_str()
    };
    if let Some(id) = color_id(color) {
        v["colorId"] = json!(id.to_string());
    }
    v
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct GTime {
    date: Option<String>,
    date_time: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct GExt {
    private: std::collections::HashMap<String, String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GEvent {
    id: String,
    status: String,
    summary: Option<String>,
    description: Option<String>,
    location: Option<String>,
    color_id: Option<String>,
    start: GTime,
    end: GTime,
    recurring_event_id: Option<String>,
    extended_properties: Option<GExt>,
}

/// A Google event in our shape.
#[derive(Debug, Clone, PartialEq)]
pub struct Remote {
    pub google_id: String,
    pub title: String,
    pub notes: String,
    pub location: String,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub color: String,
    pub category: String,
    pub done: bool,
    pub recurring: bool,
}

fn local_when(t: &GTime) -> Option<(String, bool)> {
    if let Some(d) = &t.date {
        return NaiveDate::parse_from_str(d, "%Y-%m-%d")
            .ok()
            .map(|d| (When::Day(d).format(), true));
    }
    let dt = DateTime::parse_from_rfc3339(t.date_time.as_deref()?).ok()?;
    Some((
        When::At(dt.with_timezone(&Local).naive_local()).format(),
        false,
    ))
}

pub fn from_google(g: &GEvent) -> Option<Remote> {
    if g.id.is_empty() || g.status == "cancelled" {
        return None;
    }
    let (start, all_day) = local_when(&g.start)?;
    let (end, _) = local_when(&g.end)?;
    let private = g.extended_properties.as_ref().map(|e| &e.private);
    let category = private
        .and_then(|p| p.get("jarvisCategory"))
        .filter(|c| super::CATEGORIES.iter().any(|(id, _, _)| id == c))
        .cloned()
        .unwrap_or_else(|| "google".into());
    let color = g
        .color_id
        .as_deref()
        .and_then(|c| c.parse::<u8>().ok())
        .and_then(color_by_id)
        .unwrap_or("");
    // Our own category colour comes back as an explicit colorId: keep it implicit.
    let color = if color == category_color(&category) {
        ""
    } else {
        color
    };
    let title = g
        .summary
        .clone()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "(Без названия)".into());
    Some(Remote {
        google_id: g.id.clone(),
        title,
        notes: g.description.clone().unwrap_or_default(),
        location: g.location.clone().unwrap_or_default(),
        start,
        end,
        all_day,
        color: color.to_string(),
        category,
        done: private
            .and_then(|p| p.get("jarvisDone"))
            .is_some_and(|d| d == "1"),
        recurring: g.recurring_event_id.is_some(),
    })
}

fn calendar_id(planner: &Planner) -> String {
    let c = planner
        .store()
        .settings()
        .planner
        .google_calendar_id
        .trim()
        .to_string();
    if c.is_empty() {
        "primary".into()
    } else {
        c
    }
}

fn local_rows(planner: &Planner, filter: &str) -> AppResult<Vec<(CalEvent, String)>> {
    planner.store().with_conn(|conn| {
        let mut stmt = conn.prepare(&format!(
            "SELECT {}, sync_state FROM planner_events WHERE {filter}",
            super::COLUMNS
        ))?;
        let rows = stmt.query_map([], |r| Ok((super::row_event(r)?, r.get::<_, String>(14)?)))?;
        Ok(rows.filter_map(Result::ok).collect())
    })
}

/// Push local changes, then mirror Google's window.
pub async fn sync(planner: &Arc<Planner>) -> AppResult<SyncStatus> {
    if !connected(planner) {
        return Ok(status(planner));
    }
    let _one = planner.google.sync_lock.lock().await;
    planner.google.state.lock().syncing = true;
    emit_status(planner);
    let res = sync_inner(planner).await;
    {
        let mut st = planner.google.state.lock();
        st.syncing = false;
        st.error = res.as_ref().err().map(|e| e.to_string());
    }
    match &res {
        Ok(changed) => {
            let _ = planner
                .store()
                .kv_set(KV_LAST_SYNC, &chrono::Utc::now().to_rfc3339());
            if *changed > 0 {
                if let Some(app) = planner.app() {
                    let _ = app.emit(EVT_CHANGED, ());
                }
            }
        }
        Err(e) => tracing::warn!("google sync: {e}"),
    }
    emit_status(planner);
    res.map(|_| status(planner))
}

enum PatchOutcome {
    Updated {
        id: String,
        updated_at: String,
    },
    Reinserted {
        id: String,
        google_id: String,
        updated_at: String,
    },
}

async fn post_remote(
    planner: &Planner,
    api_base: &str,
    cal: &str,
    token: &str,
    e: &CalEvent,
) -> AppResult<String> {
    let url = events_url_with_base(api_base, cal, None);
    let (code, v) = call_with_token(
        planner,
        token,
        reqwest::Method::POST,
        url,
        Some(&to_google(e)),
    )
    .await?;
    if code >= 300 {
        return Err(api_error(code, &v));
    }
    Ok(v.get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string())
}

async fn push_changes(
    planner: &Arc<Planner>,
    api_base: &str,
    cal: &str,
    token: &str,
) -> AppResult<()> {
    // 1. Deletions.
    let deletes = {
        let p = Arc::clone(planner);
        crate::platform::blocking(move || local_rows(&p, FILTER_DELETE)).await?
    };
    if !deletes.is_empty() {
        let mut succeeded = Vec::with_capacity(deletes.len());
        let mut first_err = None;
        let mut stream = stream::iter(deletes)
            .map(|(e, _)| async move {
                let gid = e.google_id.unwrap_or_default();
                let url = events_url_with_base(api_base, cal, Some(&gid));
                let (code, v) =
                    call_with_token(planner, token, reqwest::Method::DELETE, url, None).await?;
                if code < 300 || code == 404 || code == 410 {
                    Ok(e.id)
                } else {
                    Err(api_error(code, &v))
                }
            })
            .buffer_unordered(PUSH_CONCURRENCY);
        while let Some(res) = stream.next().await {
            match res {
                Ok(id) => succeeded.push(id),
                Err(err) => {
                    first_err = Some(err);
                    break;
                }
            }
        }
        drop(stream);
        if !succeeded.is_empty() {
            let p = Arc::clone(planner);
            crate::platform::blocking(move || {
                p.store().with_conn(|conn| {
                    let tx = conn.unchecked_transaction()?;
                    {
                        let mut stmt =
                            tx.prepare_cached("DELETE FROM planner_events WHERE id = ?1")?;
                        for id in &succeeded {
                            stmt.execute(params![id])?;
                        }
                    }
                    tx.commit()?;
                    Ok(())
                })
            })
            .await?;
        }
        if let Some(err) = first_err {
            return Err(err);
        }
    }

    // 2. New local events.
    let inserts = {
        let p = Arc::clone(planner);
        crate::platform::blocking(move || local_rows(&p, FILTER_INSERT)).await?
    };
    if !inserts.is_empty() {
        let mut succeeded = Vec::with_capacity(inserts.len());
        let mut first_err = None;
        let mut stream = stream::iter(inserts)
            .map(|(e, _)| async move {
                let gid = post_remote(planner, api_base, cal, token, &e).await?;
                Ok::<_, AppError>((e.id, gid, e.updated_at))
            })
            .buffer_unordered(PUSH_CONCURRENCY);
        while let Some(res) = stream.next().await {
            match res {
                Ok(row) => succeeded.push(row),
                Err(err) => {
                    first_err = Some(err);
                    break;
                }
            }
        }
        drop(stream);
        if !succeeded.is_empty() {
            let p = Arc::clone(planner);
            crate::platform::blocking(move || {
                p.store().with_conn(|conn| {
                    let tx = conn.unchecked_transaction()?;
                    {
                        // Edited while the upload ran: send that edit next time.
                        let mut stmt = tx.prepare_cached(
                            "UPDATE planner_events SET google_id = ?2, sync_state = CASE WHEN updated_at = ?3 THEN '' ELSE 'push' END WHERE id = ?1",
                        )?;
                        for (id, gid, updated_at) in &succeeded {
                            stmt.execute(params![id, gid, updated_at])?;
                        }
                    }
                    tx.commit()?;
                    Ok(())
                })
            })
            .await?;
        }
        if let Some(err) = first_err {
            return Err(err);
        }
    }

    // 3. Edited local events.
    let patches = {
        let p = Arc::clone(planner);
        crate::platform::blocking(move || local_rows(&p, FILTER_PATCH)).await?
    };
    if !patches.is_empty() {
        let mut succeeded = Vec::with_capacity(patches.len());
        let mut first_err = None;
        let mut stream = stream::iter(patches)
            .map(|(e, _)| async move {
                let gid = e.google_id.clone().unwrap_or_default();
                let url = events_url_with_base(api_base, cal, Some(&gid));
                let body = to_google(&e);
                let (code, v) =
                    call_with_token(planner, token, reqwest::Method::PATCH, url, Some(&body))
                        .await?;
                match code {
                    200..=299 => Ok(PatchOutcome::Updated {
                        id: e.id,
                        updated_at: e.updated_at,
                    }),
                    404 | 410 => {
                        let new_gid = post_remote(planner, api_base, cal, token, &e).await?;
                        Ok(PatchOutcome::Reinserted {
                            id: e.id,
                            google_id: new_gid,
                            updated_at: e.updated_at,
                        })
                    }
                    _ => Err(api_error(code, &v)),
                }
            })
            .buffer_unordered(PUSH_CONCURRENCY);
        while let Some(res) = stream.next().await {
            match res {
                Ok(outcome) => succeeded.push(outcome),
                Err(err) => {
                    first_err = Some(err);
                    break;
                }
            }
        }
        drop(stream);
        if !succeeded.is_empty() {
            let p = Arc::clone(planner);
            crate::platform::blocking(move || {
                p.store().with_conn(|conn| {
                    let tx = conn.unchecked_transaction()?;
                    {
                        let mut update_stmt = tx.prepare_cached(
                            "UPDATE planner_events SET sync_state = '' WHERE id = ?1 AND updated_at = ?2",
                        )?;
                        let mut reinsert_stmt = tx.prepare_cached(
                            "UPDATE planner_events SET google_id = ?2, sync_state = CASE WHEN updated_at = ?3 THEN '' ELSE 'push' END WHERE id = ?1",
                        )?;
                        for outcome in &succeeded {
                            match outcome {
                                PatchOutcome::Updated { id, updated_at } => {
                                    update_stmt.execute(params![id, updated_at])?;
                                }
                                PatchOutcome::Reinserted { id, google_id, updated_at } => {
                                    reinsert_stmt.execute(params![id, google_id, updated_at])?;
                                }
                            }
                        }
                    }
                    tx.commit()?;
                    Ok(())
                })
            })
            .await?;
        }
        if let Some(err) = first_err {
            return Err(err);
        }
    }

    Ok(())
}

async fn sync_inner(planner: &Arc<Planner>) -> AppResult<usize> {
    let token = access_token(planner).await?;
    sync_with_base(planner, API, &token).await
}

async fn sync_with_base(planner: &Arc<Planner>, api_base: &str, token: &str) -> AppResult<usize> {
    let cal = calendar_id(planner);
    push_changes(planner, api_base, &cal, token).await?;

    // 4. Pull the window.
    let from = today() - CDur::days(BACK_DAYS);
    let to = today() + CDur::days(AHEAD_DAYS);
    let day_start = |d: NaiveDate| {
        Local
            .from_local_datetime(&d.and_hms_opt(0, 0, 0).expect("midnight"))
            .earliest()
            .map(|t| t.to_rfc3339())
            .unwrap_or_default()
    };
    let mut remote = Vec::new();
    let mut page: Option<String> = None;
    loop {
        let mut u = events_url_with_base(api_base, &cal, None);
        {
            let mut q = u.query_pairs_mut();
            q.append_pair("timeMin", &day_start(from));
            q.append_pair("timeMax", &day_start(to));
            q.append_pair("singleEvents", "true");
            q.append_pair("maxResults", "2500");
            if let Some(p) = &page {
                q.append_pair("pageToken", p);
            }
        }
        let (code, v) = call_with_token(planner, token, reqwest::Method::GET, u, None).await?;
        if code >= 300 {
            return Err(api_error(code, &v));
        }
        let items: Vec<GEvent> =
            serde_json::from_value(v.get("items").cloned().unwrap_or(json!([])))
                .unwrap_or_default();
        remote.extend(items.iter().filter_map(from_google));
        page = v
            .get("nextPageToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if page.is_none() || remote.len() > 20_000 {
            break;
        }
    }
    let p = Arc::clone(planner);
    let from_s = from.format("%Y-%m-%d").to_string();
    let to_s = to.format("%Y-%m-%d").to_string();
    crate::platform::blocking(move || apply_remote(&p, &remote, &from_s, &to_s)).await
}

/// Mirror Google's events into SQLite; local rows with unsent changes win.
pub fn apply_remote(
    planner: &Planner,
    remote: &[Remote],
    from: &str,
    to: &str,
) -> AppResult<usize> {
    let now = chrono::Utc::now().to_rfc3339();
    planner.store().with_conn(|conn| {
        let tx = conn.unchecked_transaction()?;
        let mut local_by_gid: HashMap<String, LocalEventRow> = {
            let mut stmt = tx.prepare_cached(
                "SELECT google_id, id, sync_state, deleted, title, notes, location, start_at, end_at, all_day, color, category, done
                 FROM planner_events WHERE google_id IS NOT NULL",
            )?;
            let rows = stmt.query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    LocalEventRow {
                        id: x.get(1)?,
                        sync_state: x.get(2)?,
                        deleted: x.get(3)?,
                        title: x.get(4)?,
                        notes: x.get(5)?,
                        location: x.get(6)?,
                        start_at: x.get(7)?,
                        end_at: x.get(8)?,
                        all_day: x.get::<_, i64>(9)? != 0,
                        color: x.get(10)?,
                        category: x.get(11)?,
                        done: x.get::<_, i64>(12)? != 0,
                    },
                ))
            })?;
            let mut map = HashMap::new();
            for row in rows.flatten() {
                map.insert(row.0, row.1);
            }
            map
        };

        let mut changed = 0;
        let mut seen = HashSet::with_capacity(remote.len());
        for r in remote {
            seen.insert(r.google_id.as_str());
            if let Some(local) = local_by_gid.get_mut(&r.google_id) {
                if local.sync_state.is_empty() && local.deleted == 0 {
                    let same = (
                        local.title.as_str(),
                        local.notes.as_str(),
                        local.location.as_str(),
                        local.start_at.as_str(),
                        local.end_at.as_str(),
                        local.all_day,
                        local.color.as_str(),
                        local.category.as_str(),
                        local.done,
                    ) == (
                        r.title.as_str(),
                        r.notes.as_str(),
                        r.location.as_str(),
                        r.start.as_str(),
                        r.end.as_str(),
                        r.all_day,
                        r.color.as_str(),
                        r.category.as_str(),
                        r.done,
                    );
                    if !same {
                        let mut update_stmt = tx.prepare_cached(
                            "UPDATE planner_events SET title = ?2, notes = ?3, location = ?4, start_at = ?5, end_at = ?6, all_day = ?7, color = ?8,
                             category = ?9, done = ?10, recurring = ?11, updated_at = ?12 WHERE id = ?1",
                        )?;
                        update_stmt.execute(params![
                            local.id,
                            r.title,
                            r.notes,
                            r.location,
                            r.start,
                            r.end,
                            r.all_day as i64,
                            r.color,
                            r.category,
                            r.done as i64,
                            r.recurring as i64,
                            now
                        ])?;
                        local.title = r.title.clone();
                        local.notes = r.notes.clone();
                        local.location = r.location.clone();
                        local.start_at = r.start.clone();
                        local.end_at = r.end.clone();
                        local.all_day = r.all_day;
                        local.color = r.color.clone();
                        local.category = r.category.clone();
                        local.done = r.done;
                        changed += 1;
                    }
                }
            } else {
                let id = uuid::Uuid::new_v4().to_string();
                let mut insert_stmt = tx.prepare_cached(
                    "INSERT INTO planner_events(id, title, notes, location, start_at, end_at, all_day, color, category, done, origin, google_id, recurring, created_at, updated_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'google', ?11, ?12, ?13, ?13)",
                )?;
                insert_stmt.execute(params![
                    id,
                    r.title,
                    r.notes,
                    r.location,
                    r.start,
                    r.end,
                    r.all_day as i64,
                    r.color,
                    r.category,
                    r.done as i64,
                    r.google_id,
                    r.recurring as i64,
                    now
                ])?;
                local_by_gid.insert(
                    r.google_id.clone(),
                    LocalEventRow {
                        id,
                        sync_state: String::new(),
                        deleted: 0,
                        title: r.title.clone(),
                        notes: r.notes.clone(),
                        location: r.location.clone(),
                        start_at: r.start.clone(),
                        end_at: r.end.clone(),
                        all_day: r.all_day,
                        color: r.color.clone(),
                        category: r.category.clone(),
                        done: r.done,
                    },
                );
                changed += 1;
            }
        }

        // Deleted in Google: gone here too (unless edited here meanwhile).
        for (google_id, row) in &local_by_gid {
            if row.deleted == 0
                && row.sync_state.is_empty()
                && row.start_at.as_str() >= from
                && row.start_at.as_str() < to
                && !seen.contains(google_id.as_str())
            {
                let mut delete_stmt = tx.prepare_cached("DELETE FROM planner_events WHERE id = ?1")?;
                delete_stmt.execute(params![row.id])?;
                changed += 1;
            }
        }
        tx.commit()?;
        Ok(changed)
    })
}

/// Sync shortly after start, after local changes (debounced) and every
/// three minutes.
pub fn spawn(planner: Arc<Planner>) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        loop {
            if connected(&planner) {
                let _ = sync(&planner).await;
            }
            tokio::select! {
                _ = planner.google.notify.notified() => tokio::time::sleep(Duration::from_millis(1200)).await,
                _ = tokio::time::sleep(Duration::from_secs(180)) => {}
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planner::{EventInput, EventPatch};
    use crate::store::Store;

    fn planner() -> Arc<Planner> {
        Planner::new_headless(Arc::new(Store::in_memory().unwrap()))
    }

    fn gevent(v: Value) -> GEvent {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn google_events_map_to_ours() {
        let timed = from_google(&gevent(json!({
            "id": "abc", "status": "confirmed", "summary": " Созвон ", "colorId": "11",
            "start": { "dateTime": "2026-11-23T10:00:00Z" }, "end": { "dateTime": "2026-11-23T11:00:00Z" },
            "recurringEventId": "base"
        })))
        .unwrap();
        assert_eq!(timed.title, "Созвон");
        assert!(!timed.all_day && timed.recurring);
        assert_eq!(timed.color, "tomato");
        assert_eq!(timed.category, "google");
        let expect = DateTime::parse_from_rfc3339("2026-11-23T10:00:00Z")
            .unwrap()
            .with_timezone(&Local)
            .format("%Y-%m-%dT%H:%M")
            .to_string();
        assert_eq!(timed.start, expect);

        let day = from_google(&gevent(json!({
            "id": "d1", "start": { "date": "2026-11-24" }, "end": { "date": "2026-11-25" }, "colorId": "10",
            "extendedProperties": { "private": { "jarvisCategory": "sport", "jarvisDone": "1" } }
        })))
        .unwrap();
        assert!(day.all_day && day.done);
        assert_eq!(
            (day.start.as_str(), day.end.as_str()),
            ("2026-11-24", "2026-11-25")
        );
        assert_eq!(day.category, "sport");
        // basil is sport's own colour: stored as «the calendar's».
        assert_eq!(day.color, "");
        assert_eq!(day.title, "(Без названия)");

        assert!(from_google(&gevent(
            json!({ "id": "x", "status": "cancelled", "start": {}, "end": {} })
        ))
        .is_none());
    }

    #[test]
    fn our_events_go_up_with_colour_and_category() {
        let p = planner();
        let e = p
            .create(EventInput {
                title: "Зал".into(),
                start: "2026-11-25T18:00".into(),
                end: Some("2026-11-25T19:00".into()),
                category: Some("sport".into()),
                ..Default::default()
            })
            .unwrap()
            .remove(0);
        let g = to_google(&e);
        assert_eq!(g["summary"], "Зал");
        assert_eq!(g["colorId"], "10");
        assert_eq!(
            g["extendedProperties"]["private"]["jarvisCategory"],
            "sport"
        );
        let start = g["start"]["dateTime"].as_str().unwrap();
        assert_eq!(
            DateTime::parse_from_rfc3339(start)
                .unwrap()
                .with_timezone(&Local)
                .format("%Y-%m-%dT%H:%M")
                .to_string(),
            "2026-11-25T18:00"
        );
        let all = p
            .create(EventInput {
                title: "Выходной".into(),
                start: "2026-11-28".into(),
                all_day: Some(true),
                ..Default::default()
            })
            .unwrap()
            .remove(0);
        let g = to_google(&all);
        assert_eq!(g["start"]["date"], "2026-11-28");
        assert_eq!(g["end"]["date"], "2026-11-29");
    }

    #[test]
    fn remote_window_is_mirrored_and_local_edits_win() {
        let p = planner();
        let remote = |id: &str, title: &str, start: &str| Remote {
            google_id: id.into(),
            title: title.into(),
            notes: String::new(),
            location: String::new(),
            start: start.into(),
            end: start.replace("T10", "T11"),
            all_day: false,
            color: String::new(),
            category: "google".into(),
            done: false,
            recurring: false,
        };
        let r1 = remote("g1", "Встреча", "2026-11-23T10:00");
        let r2 = remote("g2", "Обед", "2026-11-24T10:00");
        assert_eq!(
            apply_remote(&p, &[r1.clone(), r2.clone()], "2026-11-01", "2026-12-31").unwrap(),
            2
        );
        assert_eq!(p.list("2026-11-23", "2026-11-25").unwrap().len(), 2);
        // Same again: nothing changes.
        assert_eq!(
            apply_remote(&p, &[r1.clone(), r2.clone()], "2026-11-01", "2026-12-31").unwrap(),
            0
        );

        // Edited here, not yet pushed: Google's older copy does not overwrite it.
        let local = p.list("2026-11-23", "2026-11-24").unwrap().remove(0);
        p.update(
            &local.id,
            EventPatch {
                title: Some("Встреча с Аней".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let renamed = Remote {
            title: "Встреча (Google)".into(),
            ..r1.clone()
        };
        apply_remote(&p, &[renamed, r2.clone()], "2026-11-01", "2026-12-31").unwrap();
        assert_eq!(p.get(&local.id).unwrap().title, "Встреча с Аней");

        // Deleted in Google (g2 missing from the window): deleted here.
        apply_remote(&p, std::slice::from_ref(&r1), "2026-11-01", "2026-12-31").unwrap();
        assert!(p.list("2026-11-24", "2026-11-25").unwrap().is_empty());
        // Outside the window nothing is touched.
        apply_remote(&p, std::slice::from_ref(&r2), "2026-11-01", "2026-12-31").unwrap();
        apply_remote(&p, &[], "2027-01-01", "2027-02-01").unwrap();
        assert_eq!(p.list("2026-11-24", "2026-11-25").unwrap().len(), 1);
    }

    #[test]
    fn deleting_a_synced_event_waits_for_google() {
        let p = planner();
        apply_remote(
            &p,
            &[Remote {
                google_id: "g9".into(),
                title: "Синк".into(),
                notes: String::new(),
                location: String::new(),
                start: "2026-11-23T10:00".into(),
                end: "2026-11-23T11:00".into(),
                all_day: false,
                color: String::new(),
                category: "google".into(),
                done: false,
                recurring: false,
            }],
            "2026-11-01",
            "2026-12-31",
        )
        .unwrap();
        let e = p.list("2026-11-23", "2026-11-24").unwrap().remove(0);
        p.delete(&e.id, false).unwrap();
        // Hidden at once, kept for the remote delete.
        assert!(p.list("2026-11-23", "2026-11-24").unwrap().is_empty());
        assert_eq!(
            local_rows(&p, "deleted = 1 AND sync_state = 'delete'")
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn urls_and_tokens() {
        assert_eq!(
            events_url("primary", None).as_str(),
            "https://www.googleapis.com/calendar/v3/calendars/primary/events"
        );
        assert_eq!(
            events_url("me@gmail.com", Some("a_b")).as_str(),
            "https://www.googleapis.com/calendar/v3/calendars/me@gmail.com/events/a_b"
        );
        let payload =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"email":"me@gmail.com"}"#);
        assert_eq!(
            email_from_id_token(&format!("h.{payload}.s")).as_deref(),
            Some("me@gmail.com")
        );
        assert_eq!(form(&[("a", "1 2"), ("b", "ä")]), "a=1+2&b=%C3%A4");
    }

    #[test]
    fn apply_remote_uses_single_select_regardless_of_event_count() {
        use rusqlite::ffi;
        use std::ffi::CStr;
        use std::os::raw::{c_int, c_uint, c_void};
        use std::sync::atomic::{AtomicUsize, Ordering};

        unsafe extern "C" fn count_selects(
            mask: c_uint,
            ctx: *mut c_void,
            p: *mut c_void,
            _x: *mut c_void,
        ) -> c_int {
            if mask == ffi::SQLITE_TRACE_STMT as c_uint && !p.is_null() && !ctx.is_null() {
                let sql_ptr = ffi::sqlite3_sql(p as *mut ffi::sqlite3_stmt);
                if !sql_ptr.is_null() {
                    if let Ok(sql) = CStr::from_ptr(sql_ptr).to_str() {
                        let trimmed = sql.trim_start();
                        if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("SELECT") {
                            (&*(ctx as *const AtomicUsize)).fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }
            0
        }

        let p = planner();
        let make = |i: usize, title: &str| Remote {
            google_id: format!("g-{i:04}"),
            title: title.into(),
            notes: String::new(),
            location: String::new(),
            start: format!("2026-11-{:02}T10:00", 1 + (i % 28)),
            end: format!("2026-11-{:02}T11:00", 1 + (i % 28)),
            all_day: false,
            color: String::new(),
            category: "google".into(),
            done: false,
            recurring: false,
        };
        let initial: Vec<Remote> = (0..100).map(|i| make(i, &format!("Event {i}"))).collect();
        assert_eq!(
            apply_remote(&p, &initial, "2026-11-01", "2026-12-01").unwrap(),
            100
        );

        let selects = Arc::new(AtomicUsize::new(0));
        let ctx_ptr = Arc::as_ptr(&selects) as *mut c_void;
        p.store()
            .with_conn(|conn| {
                unsafe {
                    ffi::sqlite3_trace_v2(
                        conn.handle(),
                        ffi::SQLITE_TRACE_STMT as c_uint,
                        Some(count_selects),
                        ctx_ptr,
                    );
                }
                Ok(())
            })
            .unwrap();

        // Unchanged pass: 100 remote events, exactly 1 SELECT.
        selects.store(0, Ordering::Relaxed);
        assert_eq!(
            apply_remote(&p, &initial, "2026-11-01", "2026-12-01").unwrap(),
            0
        );
        assert_eq!(selects.load(Ordering::Relaxed), 1);

        // Mixed pass (10 updated, 5 deleted, 5 inserted): still exactly 1 SELECT.
        let mut mixed: Vec<Remote> = initial[5..].to_vec();
        for item in mixed.iter_mut().take(10) {
            item.title.push_str(" updated");
        }
        for i in 100..105 {
            mixed.push(make(i, &format!("New {i}")));
        }
        selects.store(0, Ordering::Relaxed);
        assert_eq!(
            apply_remote(&p, &mixed, "2026-11-01", "2026-12-01").unwrap(),
            20
        );
        assert_eq!(selects.load(Ordering::Relaxed), 1);

        p.store()
            .with_conn(|conn| {
                unsafe {
                    ffi::sqlite3_trace_v2(conn.handle(), 0, None, std::ptr::null_mut());
                }
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn pending_sync_queries_use_partial_index() {
        let p = planner();
        for (name, filter) in [
            ("delete", FILTER_DELETE),
            ("insert", FILTER_INSERT),
            ("patch", FILTER_PATCH),
        ] {
            let plan: Vec<String> = p
                .store()
                .with_conn(|conn| {
                    let sql = format!("EXPLAIN QUERY PLAN SELECT {}, sync_state FROM planner_events WHERE {filter}", super::super::COLUMNS);
                    let mut stmt = conn.prepare(&sql)?;
                    let rows = stmt.query_map([], |r| r.get::<_, String>(3))?;
                    Ok(rows.filter_map(Result::ok).collect())
                })
                .unwrap();
            assert!(
                plan.iter()
                    .any(|line| line.contains("planner_events_pending")),
                "expected {name} query to use planner_events_pending, got: {plan:?}"
            );
        }
    }

    async fn spawn_mock_http<F, Fut>(handler: F) -> String
    where
        F: Fn(String, String, String) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = (u16, String)> + Send + 'static,
    {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let handler = Arc::new(handler);
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 32768];
                    let mut len = 0;
                    let mut header_end = None;
                    let mut content_len = 0usize;
                    while len < buf.len() {
                        let n = sock.read(&mut buf[len..]).await.unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        len += n;
                        if header_end.is_none() {
                            if let Some(pos) = buf[..len].windows(4).position(|w| w == b"\r\n\r\n")
                            {
                                header_end = Some(pos + 4);
                                let head = String::from_utf8_lossy(&buf[..pos]);
                                for line in head.lines() {
                                    if let Some((k, v)) = line.split_once(':') {
                                        if k.eq_ignore_ascii_case("content-length") {
                                            content_len = v.trim().parse().unwrap_or(0);
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(he) = header_end {
                            if len >= he + content_len {
                                break;
                            }
                        }
                    }
                    let he = header_end.unwrap_or(len);
                    let head = String::from_utf8_lossy(&buf[..he]);
                    let mut first = head.lines().next().unwrap_or("").split_whitespace();
                    let method = first.next().unwrap_or("GET").to_string();
                    let path = first.next().unwrap_or("/").to_string();
                    let body = String::from_utf8_lossy(&buf[he..len]).to_string();
                    let (status, resp_body) = handler(method, path, body).await;
                    let resp = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        resp_body.len(),
                        resp_body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    #[tokio::test]
    async fn concurrent_push_honors_updated_at_guard_and_404_410_reinsert() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let p = planner();
        // 1. Seed two synced events to test PATCH 404 -> POST reinsert, PATCH 410 -> POST reinsert, and PATCH 200 with concurrent edit.
        apply_remote(
            &p,
            &[
                Remote {
                    google_id: "gid-404".into(),
                    title: "Missing".into(),
                    notes: String::new(),
                    location: String::new(),
                    start: "2026-11-23T10:00".into(),
                    end: "2026-11-23T11:00".into(),
                    all_day: false,
                    color: String::new(),
                    category: "google".into(),
                    done: false,
                    recurring: false,
                },
                Remote {
                    google_id: "gid-410".into(),
                    title: "Gone".into(),
                    notes: String::new(),
                    location: String::new(),
                    start: "2026-11-23T12:00".into(),
                    end: "2026-11-23T13:00".into(),
                    all_day: false,
                    color: String::new(),
                    category: "google".into(),
                    done: false,
                    recurring: false,
                },
                Remote {
                    google_id: "gid-race".into(),
                    title: "Race".into(),
                    notes: String::new(),
                    location: String::new(),
                    start: "2026-11-23T14:00".into(),
                    end: "2026-11-23T15:00".into(),
                    all_day: false,
                    color: String::new(),
                    category: "google".into(),
                    done: false,
                    recurring: false,
                },
                Remote {
                    google_id: "gid-del".into(),
                    title: "ToDelete".into(),
                    notes: String::new(),
                    location: String::new(),
                    start: "2026-11-23T16:00".into(),
                    end: "2026-11-23T17:00".into(),
                    all_day: false,
                    color: String::new(),
                    category: "google".into(),
                    done: false,
                    recurring: false,
                },
            ],
            "2026-11-01",
            "2026-12-01",
        )
        .unwrap();

        let all = p.list("2026-11-23", "2026-11-24").unwrap();
        let ev_404 = all
            .iter()
            .find(|e| e.google_id.as_deref() == Some("gid-404"))
            .unwrap()
            .id
            .clone();
        let ev_410 = all
            .iter()
            .find(|e| e.google_id.as_deref() == Some("gid-410"))
            .unwrap()
            .id
            .clone();
        let ev_race = all
            .iter()
            .find(|e| e.google_id.as_deref() == Some("gid-race"))
            .unwrap()
            .id
            .clone();
        let ev_del = all
            .iter()
            .find(|e| e.google_id.as_deref() == Some("gid-del"))
            .unwrap()
            .id
            .clone();

        p.update(
            &ev_404,
            EventPatch {
                title: Some("Missing edited".into()),
                ..Default::default()
            },
        )
        .unwrap();
        p.update(
            &ev_410,
            EventPatch {
                title: Some("Gone edited".into()),
                ..Default::default()
            },
        )
        .unwrap();
        p.update(
            &ev_race,
            EventPatch {
                title: Some("Race edited 1".into()),
                ..Default::default()
            },
        )
        .unwrap();
        p.delete(&ev_del, false).unwrap();

        // Also create 10 brand-new local events to verify concurrent POSTs.
        for i in 0..10 {
            p.create(EventInput {
                title: format!("New {i}"),
                start: "2026-11-25T10:00".into(),
                ..Default::default()
            })
            .unwrap();
        }

        let post_seq = Arc::new(AtomicUsize::new(1));
        let in_flight = Arc::new(AtomicUsize::new(0));
        let peak_in_flight = Arc::new(AtomicUsize::new(0));
        let peak_check = Arc::clone(&peak_in_flight);
        let p_for_srv = Arc::clone(&p);
        let ev_race_for_srv = ev_race.clone();

        let base = spawn_mock_http(move |method, path, _body| {
            let post_seq = Arc::clone(&post_seq);
            let in_flight = Arc::clone(&in_flight);
            let peak_in_flight = Arc::clone(&peak_in_flight);
            let p_for_srv = Arc::clone(&p_for_srv);
            let ev_race_for_srv = ev_race_for_srv.clone();
            async move {
                let cur = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                peak_in_flight.fetch_max(cur, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(15)).await;
                let resp = match (method.as_str(), path.as_str()) {
                    ("DELETE", p) if p.ends_with("/gid-del") => (204, String::new()),
                    ("POST", _) => {
                        let id = post_seq.fetch_add(1, Ordering::SeqCst);
                        (200, json!({ "id": format!("created-{id}") }).to_string())
                    }
                    ("PATCH", p) if p.ends_with("/gid-404") => (
                        404,
                        json!({ "error": { "message": "not found" } }).to_string(),
                    ),
                    ("PATCH", p) if p.ends_with("/gid-410") => {
                        (410, json!({ "error": { "message": "gone" } }).to_string())
                    }
                    ("PATCH", p) if p.ends_with("/gid-race") => {
                        // Simulate user editing the event while PATCH is in flight!
                        let _ = p_for_srv.update(
                            &ev_race_for_srv,
                            EventPatch {
                                title: Some("Race edited 2".into()),
                                ..Default::default()
                            },
                        );
                        (200, json!({ "id": "gid-race" }).to_string())
                    }
                    _ => (200, json!({}).to_string()),
                };
                in_flight.fetch_sub(1, Ordering::SeqCst);
                resp
            }
        })
        .await;

        push_changes(&p, &base, "primary", "tok").await.unwrap();

        let peak = peak_check.load(Ordering::SeqCst);
        assert!(
            peak > 1 && peak <= PUSH_CONCURRENCY,
            "expected bounded concurrency in 2..={PUSH_CONCURRENCY}, got {peak}"
        );

        // Deleted row is gone from SQLite.
        assert!(local_rows(&p, FILTER_DELETE).unwrap().is_empty());
        // All 10 new local events received google_id and cleared sync_state.
        assert!(local_rows(&p, FILTER_INSERT).unwrap().is_empty());
        // 404 and 410 were re-inserted with new google_ids and cleared sync_state.
        let r404 = p.get(&ev_404).unwrap();
        let r410 = p.get(&ev_410).unwrap();
        assert!(r404
            .google_id
            .as_deref()
            .unwrap_or("")
            .starts_with("created-"));
        assert!(r410
            .google_id
            .as_deref()
            .unwrap_or("")
            .starts_with("created-"));
        // The concurrently edited event MUST keep sync_state = 'push'.
        let pending_patches = local_rows(&p, FILTER_PATCH).unwrap();
        assert_eq!(pending_patches.len(), 1);
        assert_eq!(pending_patches[0].0.id, ev_race);
        assert_eq!(pending_patches[0].1, "push");
    }

    #[tokio::test]
    async fn concurrent_push_stops_on_fatal_error_and_commits_succeeded() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let p = planner();
        *p.google.access.lock() = Some((
            "cached-tok".into(),
            Instant::now() + Duration::from_secs(3600),
        ));
        for i in 0..20 {
            p.create(EventInput {
                title: format!("Batch {i}"),
                start: "2026-11-26T10:00".into(),
                ..Default::default()
            })
            .unwrap();
        }

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let base = spawn_mock_http(move |_method, _path, _body| {
            let hits_srv = Arc::clone(&hits_srv);
            async move {
                let n = hits_srv.fetch_add(1, Ordering::SeqCst);
                if n < 3 {
                    (200, json!({ "id": format!("ok-{n}") }).to_string())
                } else {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                    (
                        429,
                        json!({ "error": { "message": "rate limit" } }).to_string(),
                    )
                }
            }
        })
        .await;

        let err = push_changes(&p, &base, "primary", "cached-tok")
            .await
            .unwrap_err();
        assert!(
            matches!(err, AppError::Network(_)),
            "expected AppError::Network on 429, got {err:?}"
        );
        // Already-succeeded POSTs were committed so retries won't duplicate them.
        let remaining = local_rows(&p, FILTER_INSERT).unwrap().len();
        assert!(
            remaining < 20,
            "expected already-succeeded inserts to be committed, remaining={remaining}"
        );
        // Stopped launching new requests instead of running all 20.
        assert!(
            hits.load(Ordering::SeqCst) < 20,
            "expected push to stop launching new requests after 429"
        );

        // Now test 401 clears cached access token.
        let base_401 = spawn_mock_http(|_, _, _| async {
            (
                401,
                json!({ "error": { "message": "unauthorized" } }).to_string(),
            )
        })
        .await;
        let err401 = push_changes(&p, &base_401, "primary", "cached-tok")
            .await
            .unwrap_err();
        assert!(matches!(err401, AppError::Provider(_)));
        assert!(
            p.google.access.lock().is_none(),
            "expected 401 to clear cached access token"
        );
    }
}
