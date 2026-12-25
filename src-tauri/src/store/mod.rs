//! Local persistence (SQLite): settings, conversations, task history, audit
//! log of consequential actions and explicit user memories. Secrets live in
//! Windows Credential Manager (see [`secrets`]).

pub mod clips;
#[cfg(windows)]
pub mod secrets;
#[cfg(target_os = "macos")]
#[path = "secrets_macos.rs"]
pub mod secrets;
pub mod settings;

use std::path::Path;

use chrono::Utc;
use parking_lot::{Mutex, RwLock};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::ai::types::{ChatMessage, Role};
use crate::error::{AppError, AppResult};
use settings::Settings;

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS conversations (
    id         TEXT PRIMARY KEY,
    title      TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS messages (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    payload         TEXT NOT NULL,
    tool_title      TEXT,
    tool_ok         INTEGER,
    created_at      TEXT NOT NULL,
    is_user_text    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS messages_conv ON messages(conversation_id, id);
CREATE TABLE IF NOT EXISTS tasks (
    id              TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL,
    request         TEXT NOT NULL,
    status          TEXT NOT NULL,
    steps           INTEGER NOT NULL DEFAULT 0,
    error           TEXT,
    started_at      TEXT NOT NULL,
    finished_at     TEXT
);
CREATE TABLE IF NOT EXISTS audit_log (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    at        TEXT NOT NULL,
    task_id   TEXT,
    tool      TEXT NOT NULL,
    risk      TEXT NOT NULL,
    args      TEXT NOT NULL,
    decision  TEXT NOT NULL,
    outcome   TEXT
);
CREATE INDEX IF NOT EXISTS audit_log_at ON audit_log(at);
CREATE TABLE IF NOT EXISTS memories (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    text       TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS reminders (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    kind        TEXT NOT NULL,
    text        TEXT NOT NULL,
    due_at      TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    fired_at    TEXT,
    done        INTEGER NOT NULL DEFAULT 0,
    repeat_json TEXT,
    runs        INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS reminders_due ON reminders(done, due_at);
CREATE TABLE IF NOT EXISTS lessons (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    kind       TEXT NOT NULL,
    key        TEXT NOT NULL DEFAULT '',
    value      TEXT NOT NULL,
    scope      TEXT NOT NULL DEFAULT '',
    note       TEXT NOT NULL DEFAULT '',
    source     TEXT NOT NULL DEFAULT 'model',
    hits       INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS usage_log (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    tool    TEXT NOT NULL,
    target  TEXT NOT NULL,
    hour    INTEGER NOT NULL,
    weekday INTEGER NOT NULL,
    at      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS usage_log_at ON usage_log(at);
"#;

pub struct Store {
    conn: Mutex<Connection>,
    settings_cache: RwLock<(u64, Option<Settings>)>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredMessage {
    pub message: ChatMessage,
    pub tool_title: Option<String>,
    pub tool_ok: Option<bool>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub id: i64,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: i64,
    /// reminder | timer | action
    pub kind: String,
    pub text: String,
    /// RFC 3339, UTC.
    pub due_at: String,
    pub created_at: String,
    pub fired_at: Option<String>,
    pub done: bool,
    pub repeat: Option<crate::repeat::RepeatRule>,
    pub repeat_label: Option<String>,
    pub runs: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub id: String,
    pub request: String,
    pub status: String,
    pub steps: i64,
    pub error: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn migrate_reminders(conn: &Connection) -> AppResult<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(reminders)")?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect();
    if !cols.iter().any(|c| c == "repeat_json") {
        conn.execute("ALTER TABLE reminders ADD COLUMN repeat_json TEXT", [])?;
    }
    if !cols.iter().any(|c| c == "runs") {
        conn.execute("ALTER TABLE reminders ADD COLUMN runs INTEGER NOT NULL DEFAULT 0", [])?;
    }
    Ok(())
}

fn is_user_text_message(tool_title: Option<&str>, msg: &ChatMessage, payload: &str) -> bool {
    tool_title.is_none()
        && msg.role == Role::User
        && payload.contains("\"role\":\"user\"")
        && !payload.contains("[tool-image]")
}

fn migrate_messages(conn: &Connection) -> AppResult<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(messages)")?;
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);
    if !cols.iter().any(|c| c == "is_user_text") {
        let tx = conn.unchecked_transaction()?;
        tx.execute("ALTER TABLE messages ADD COLUMN is_user_text INTEGER NOT NULL DEFAULT 0", [])?;
        tx.execute(
            "UPDATE messages \
             SET is_user_text = 1 \
             WHERE tool_title IS NULL \
               AND instr(payload, '\"role\":\"user\"') > 0 \
               AND instr(payload, '[tool-image]') = 0",
            [],
        )?;
        tx.commit()?;
    }
    conn.execute(
        "CREATE INDEX IF NOT EXISTS messages_user_text_created_at ON messages(created_at) WHERE is_user_text = 1",
        [],
    )?;
    Ok(())
}

impl Store {
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        migrate_reminders(&conn)?;
        migrate_messages(&conn)?;
        conn.execute_batch(clips::SCHEMA)?;
        conn.execute_batch(crate::hub::SCHEMA)?;
        conn.execute_batch(crate::planner::SCHEMA)?;
        conn.execute_batch(crate::mentor::SCHEMA)?;
        Ok(Store { conn: Mutex::new(conn), settings_cache: RwLock::new((0, None)) })
    }

    #[cfg(test)]
    pub fn in_memory() -> AppResult<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        migrate_reminders(&conn)?;
        migrate_messages(&conn)?;
        conn.execute_batch(clips::SCHEMA)?;
        conn.execute_batch(crate::hub::SCHEMA)?;
        conn.execute_batch(crate::planner::SCHEMA)?;
        conn.execute_batch(crate::mentor::SCHEMA)?;
        Ok(Store { conn: Mutex::new(conn), settings_cache: RwLock::new((0, None)) })
    }

    pub(crate) fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let conn = self.conn.lock();
        f(&conn)
    }

    // ---------- settings ----------

    fn normalize_settings(&self, mut settings: Settings) -> Settings {
        // Do not rebind the old credential: client_from_settings must reject
        // it until a DeepSeek key is saved explicitly.
        // Only the retired «alem» preset is migrated. A custom provider the
        // user typed in on purpose (even one on llm.alem.ai) must survive.
        if settings.provider.preset == "alem" {
            if self.kv_get("llm_key_origin").unwrap_or_default().is_empty() {
                // Older installs had unbound keys. Mark theirs as legacy
                // before returning migrated settings, never as DeepSeek's.
                let _ = self.kv_set("llm_key_origin", "https://llm.alem.ai");
            }
            settings.provider = Default::default();
        }
        if settings.voice.engine == "realtime" {
            settings.voice.engine = "local".into();
        }
        settings.appearance.normalize();
        settings.persona.normalize();
        settings.apply_mode();
        settings
    }

    pub fn settings(&self) -> Settings {
        let gen = {
            let guard = self.settings_cache.read();
            if let Some(cached) = guard.1.as_ref() {
                return cached.clone();
            }
            guard.0
        };
        let raw: Option<String> = self
            .conn
            .lock()
            .query_row("SELECT value FROM kv WHERE key = 'settings'", [], |r| r.get(0))
            .optional()
            .ok()
            .flatten();
        let settings = self.normalize_settings(raw.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
        let mut guard = self.settings_cache.write();
        if guard.0 == gen {
            guard.1 = Some(settings.clone());
        }
        settings
    }

    pub fn save_settings(&self, s: &Settings) -> AppResult<()> {
        let json = serde_json::to_string(s)?;
        {
            self.conn.lock().execute(
                "INSERT INTO kv(key, value) VALUES('settings', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json],
            )?;
        }
        let normalized = self.normalize_settings(s.clone());
        let mut guard = self.settings_cache.write();
        guard.0 = guard.0.wrapping_add(1);
        guard.1 = Some(normalized);
        Ok(())
    }

    pub fn kv_get(&self, key: &str) -> Option<String> {
        self.conn
            .lock()
            .query_row("SELECT value FROM kv WHERE key = ?1", params![key], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn kv_set(&self, key: &str, value: &str) -> AppResult<()> {
        {
            self.conn.lock().execute(
                "INSERT INTO kv(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?;
        }
        if key == "settings" {
            let mut guard = self.settings_cache.write();
            guard.0 = guard.0.wrapping_add(1);
            guard.1 = None;
        }
        Ok(())
    }

    // ---------- conversations ----------

    pub fn create_conversation(&self, id: &str) -> AppResult<()> {
        let t = now();
        self.conn.lock().execute(
            "INSERT OR IGNORE INTO conversations(id, created_at, updated_at) VALUES(?1, ?2, ?2)",
            params![id, t],
        )?;
        Ok(())
    }

    pub fn append_message(
        &self,
        conversation_id: &str,
        msg: &ChatMessage,
        tool_title: Option<&str>,
        tool_ok: Option<bool>,
    ) -> AppResult<()> {
        let payload = serde_json::to_string(msg)?;
        let is_user_text = i32::from(is_user_text_message(tool_title, msg, &payload));
        let t = now();
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO messages(conversation_id, payload, tool_title, tool_ok, created_at, is_user_text) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![conversation_id, payload, tool_title, tool_ok, t, is_user_text],
        )?;
        conn.execute("UPDATE conversations SET updated_at = ?2 WHERE id = ?1", params![conversation_id, t])?;
        Ok(())
    }

    pub fn messages(&self, conversation_id: &str) -> AppResult<Vec<StoredMessage>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT payload, tool_title, tool_ok, created_at FROM messages WHERE conversation_id = ?1 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![conversation_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<bool>>(2)?, r.get::<_, String>(3)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (payload, tool_title, tool_ok, created_at) = row?;
            if let Ok(message) = serde_json::from_str::<ChatMessage>(&payload) {
                out.push(StoredMessage { message, tool_title, tool_ok, created_at });
            }
        }
        Ok(out)
    }

    pub fn latest_conversation(&self) -> Option<String> {
        self.conn
            .lock()
            .query_row("SELECT id FROM conversations ORDER BY updated_at DESC LIMIT 1", [], |r| r.get(0))
            .optional()
            .ok()
            .flatten()
    }

    pub fn clear_history(&self) -> AppResult<()> {
        self.conn.lock().execute_batch("DELETE FROM messages; DELETE FROM conversations; DELETE FROM tasks;")?;
        Ok(())
    }

    // ---------- tasks & audit ----------

    pub fn task_started(&self, id: &str, conversation_id: &str, request: &str) -> AppResult<()> {
        self.conn.lock().execute(
            "INSERT INTO tasks(id, conversation_id, request, status, started_at) VALUES(?1, ?2, ?3, 'running', ?4)",
            params![id, conversation_id, request, now()],
        )?;
        Ok(())
    }

    pub fn task_finished(&self, id: &str, status: &str, steps: u32, error: Option<&str>) -> AppResult<()> {
        self.conn.lock().execute(
            "UPDATE tasks SET status = ?2, steps = ?3, error = ?4, finished_at = ?5 WHERE id = ?1",
            params![id, status, steps, error, now()],
        )?;
        Ok(())
    }

    pub fn recent_tasks(&self, limit: u32) -> AppResult<Vec<TaskRecord>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, request, status, steps, error, started_at, finished_at FROM tasks ORDER BY started_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |r| {
            Ok(TaskRecord {
                id: r.get(0)?,
                request: r.get(1)?,
                status: r.get(2)?,
                steps: r.get(3)?,
                error: r.get(4)?,
                started_at: r.get(5)?,
                finished_at: r.get(6)?,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn audit(&self, task_id: Option<&str>, tool: &str, risk: &str, args: &str, decision: &str, outcome: Option<&str>) {
        let res = self.conn.lock().execute(
            "INSERT INTO audit_log(at, task_id, tool, risk, args, decision, outcome) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![now(), task_id, tool, risk, args, decision, outcome],
        );
        if let Err(e) = res {
            tracing::error!("audit log write failed: {e}");
        }
    }

    // ---------- memories ----------

    pub fn add_memory(&self, text: &str) -> AppResult<i64> {
        let conn = self.conn.lock();
        conn.execute("INSERT INTO memories(text, created_at) VALUES(?1, ?2)", params![text, now()])?;
        Ok(conn.last_insert_rowid())
    }

    pub fn memories(&self) -> AppResult<Vec<Memory>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT id, text, created_at FROM memories ORDER BY id")?;
        let rows = stmt.query_map([], |r| Ok(Memory { id: r.get(0)?, text: r.get(1)?, created_at: r.get(2)? }))?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn delete_memory(&self, id: i64) -> AppResult<()> {
        self.conn.lock().execute("DELETE FROM memories WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- reminders and timers ----------

    pub fn add_reminder(&self, kind: &str, text: &str, due_at: &str) -> AppResult<i64> {
        self.add_reminder_with_repeat(kind, text, due_at, None)
    }

    pub fn add_reminder_with_repeat(
        &self,
        kind: &str,
        text: &str,
        due_at: &str,
        repeat: Option<&crate::repeat::RepeatRule>,
    ) -> AppResult<i64> {
        let repeat_json = repeat.map(serde_json::to_string).transpose()?;
        let conn = self.conn.lock();
        conn.execute(
            "INSERT INTO reminders(kind, text, due_at, created_at, repeat_json, runs) VALUES(?1, ?2, ?3, ?4, ?5, 0)",
            params![kind, text, due_at, now(), repeat_json],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Not finished yet (pending or fired and waiting for «Готово»).
    pub fn open_reminders(&self) -> AppResult<Vec<Reminder>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare(
            "SELECT id, kind, text, due_at, created_at, fired_at, done, repeat_json, runs FROM reminders WHERE done = 0 ORDER BY due_at",
        )?;
        let rows = stmt.query_map([], |r| {
            let repeat_raw: Option<String> = r.get(7)?;
            let repeat = repeat_raw.and_then(|s| serde_json::from_str::<crate::repeat::RepeatRule>(&s).ok());
            let repeat_label = repeat.as_ref().map(crate::repeat::describe_rule);
            let runs = r.get::<_, i64>(8).unwrap_or(0).max(0) as u32;
            Ok(Reminder {
                id: r.get(0)?,
                kind: r.get(1)?,
                text: r.get(2)?,
                due_at: r.get(3)?,
                created_at: r.get(4)?,
                fired_at: r.get(5)?,
                done: r.get::<_, i64>(6)? != 0,
                repeat,
                repeat_label,
                runs,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    /// Mark fired once; returns false if it already was (no double alerts),
    /// or if it was finished or moved to another time since `due_at` was read.
    pub fn mark_fired(&self, id: i64, due_at: &str) -> AppResult<bool> {
        Ok(self
            .conn
            .lock()
            .execute("UPDATE reminders SET fired_at = ?2 WHERE id = ?1 AND fired_at IS NULL AND done = 0 AND due_at = ?3", params![id, now(), due_at])?
            == 1)
    }

    pub fn finish_reminder(&self, id: i64) -> AppResult<bool> {
        Ok(self.conn.lock().execute("UPDATE reminders SET done = 1 WHERE id = ?1 AND done = 0", params![id])? == 1)
    }

    /// Finish only if still pending at `expected_due_at` (atomic claim for repeating actions whose series ended).
    pub fn finish_reminder_if_due(&self, id: i64, expected_due_at: &str) -> AppResult<bool> {
        Ok(self
            .conn
            .lock()
            .execute(
                "UPDATE reminders SET done = 1 WHERE id = ?1 AND fired_at IS NULL AND done = 0 AND due_at = ?2",
                params![id, expected_due_at],
            )?
            == 1)
    }

    /// Move to a new time and arm it again.
    pub fn reschedule_reminder(&self, id: i64, due_at: &str) -> AppResult<bool> {
        Ok(self.conn.lock().execute("UPDATE reminders SET due_at = ?2, fired_at = NULL, done = 0 WHERE id = ?1", params![id, due_at])? == 1)
    }

    pub fn extend_reminder(&self, id: i64, seconds: i64) -> AppResult<bool> {
        let conn = self.conn.lock();
        let due: Option<String> = conn
            .query_row("SELECT due_at FROM reminders WHERE id = ?1 AND done = 0", params![id], |r| r.get(0))
            .optional()?;
        let Some(due) = due else { return Ok(false) };
        let due = chrono::DateTime::parse_from_rfc3339(&due)
            .map_err(|e| AppError::internal(e.to_string()))?
            .with_timezone(&Utc);
        let new_due = chrono::Duration::try_seconds(seconds)
            .and_then(|offset| due.checked_add_signed(offset))
            .ok_or_else(|| AppError::invalid("Недопустимое время таймера"))?
            .max(Utc::now() + chrono::Duration::seconds(1));
        Ok(conn.execute(
            "UPDATE reminders SET due_at = ?2, fired_at = NULL WHERE id = ?1 AND done = 0",
            params![id, new_due.to_rfc3339()],
        )? == 1)
    }

    /// Advance a repeating reminder to its next occurrence and record `runs`.
    pub fn advance_reminder(&self, id: i64, next_due_at: &str, runs: u32) -> AppResult<bool> {
        Ok(self
            .conn
            .lock()
            .execute(
                "UPDATE reminders SET due_at = ?2, fired_at = NULL, runs = ?3, done = 0 WHERE id = ?1 AND done = 0",
                params![id, next_due_at, runs as i64],
            )?
            == 1)
    }

    /// Atomically advance a pending repeating reminder if `due_at` still matches.
    pub fn advance_reminder_if_due(&self, id: i64, expected_due_at: &str, next_due_at: &str, runs: u32) -> AppResult<bool> {
        Ok(self
            .conn
            .lock()
            .execute(
                "UPDATE reminders SET due_at = ?3, fired_at = NULL, runs = ?4, done = 0 WHERE id = ?1 AND fired_at IS NULL AND done = 0 AND due_at = ?2",
                params![id, expected_due_at, next_due_at, runs as i64],
            )?
            == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_provider_is_replaced_without_rebinding_its_key_or_losing_preferences() {
        let s = Store::in_memory().unwrap();
        s.kv_set("settings", r#"{"provider":{"preset":"alem","model":"qwen3-8","baseUrl":"https://llm.alem.ai/v1"},"persona":{"userName":"Павел"},"voice":{"wakeWord":true}}"#).unwrap();
        s.kv_set("llm_key_origin", "https://llm.alem.ai").unwrap();
        let cfg = s.settings();
        assert_eq!(cfg.provider.model, "deepseek-flash");
        // Moved to the default: Jarvis Cloud, which needs no key at all.
        assert_eq!(cfg.provider.effective_base_url(), crate::cloud::API);
        assert_eq!(cfg.persona.user_name, "Павел");
        assert!(cfg.voice.wake_word);
        assert_eq!(s.kv_get("llm_key_origin").as_deref(), Some("https://llm.alem.ai"));
    }

    #[test]
    fn custom_provider_on_the_old_alem_host_is_kept() {
        let s = Store::in_memory().unwrap();
        let mut cfg = s.settings();
        cfg.provider.preset = "custom".into();
        cfg.provider.base_url = "https://llm.alem.ai/v1".into();
        cfg.provider.model = "qwen3-8".into();
        s.save_settings(&cfg).unwrap();
        let loaded = s.settings();
        assert_eq!(loaded.provider.preset, "custom");
        assert_eq!(loaded.provider.effective_base_url(), "https://llm.alem.ai/v1");
        assert_eq!(loaded.provider.model, "qwen3-8");
    }

    #[test]
    fn unbound_legacy_key_cannot_be_mistaken_for_a_deepseek_key() {
        let s = Store::in_memory().unwrap();
        s.kv_set("settings", r#"{"provider":{"preset":"alem","model":"qwen3-8"}}"#).unwrap();
        assert_eq!(s.settings().provider.model, "deepseek-flash");
        assert_eq!(s.kv_get("llm_key_origin").as_deref(), Some("https://llm.alem.ai"));
    }

    #[test]
    fn settings_saved_before_the_clipboard_history_get_its_defaults() {
        let s = Store::in_memory().unwrap();
        s.kv_set("settings", r#"{"shortcuts":{"workspace":"Ctrl+Alt+J","voice":"Ctrl+Alt+K"},"persona":{"userName":"Павел"}}"#).unwrap();
        let cfg = s.settings();
        assert!(cfg.clipboard.enabled);
        assert_eq!((cfg.clipboard.max_items, cfg.clipboard.keep_days), (100, 7));
        assert!(cfg.clipboard.skip_secrets);
        assert!(cfg.clipboard.ignored_apps.iter().any(|a| a == "keepass"));
        assert_eq!(cfg.shortcuts.clipboard, "Ctrl+Alt+V");
        assert_eq!(cfg.shortcuts.workspace, "Ctrl+Alt+J");
        assert_eq!(cfg.persona.user_name, "Павел");
        // Voice mic conditioning fields default cleanly on old settings JSON.
        assert_eq!(cfg.voice.mic_gain_mode, "auto");
        assert_eq!(cfg.voice.mic_gain_db, 0.0);
        assert_eq!(cfg.voice.noise_suppression, "auto");
    }

    #[test]
    fn settings_roundtrip_uses_explicit_mode_for_voice_and_keeps_legacy_config() {
        let store = Store::in_memory().unwrap();
        let raw = r#"{"provider":{"preset":"ollama","model":"qwen:7b"},"voice":{"engine":"gemini-live","cloudStt":true,"ttsVoice":"edge:ru-RU-DmitryNeural","ttsPitch":3,"sttModel":"old"}}"#;
        store.kv_set("settings", raw).unwrap();
        let mut config = store.settings();
        assert_eq!(config.voice.engine, "gemini-live");
        config.provider.mode = "local".into();
        store.save_settings(&config).unwrap();
        let saved = store.settings();
        assert_eq!(saved.provider.model, "qwen:7b");
        assert_eq!(saved.voice.engine, "local");
        assert!(!saved.voice.cloud_stt);
        assert_eq!(saved.voice.tts_voice, "local:auto");
        assert!(saved.provider.fallbacks.is_empty());
    }

    #[test]
    fn settings_roundtrip_and_defaults() {
        let s = Store::in_memory().unwrap();
        let mut cfg = s.settings();
        assert_eq!(cfg.provider.model, "deepseek-flash");
        assert_eq!(cfg.appearance.skin, "amber");
        cfg.provider.model = "qwen3.8-max".into();
        cfg.appearance.skin = "silk".into();
        s.save_settings(&cfg).unwrap();
        let loaded = s.settings();
        assert_eq!(loaded.provider.model, "qwen3.8-max");
        assert_eq!(loaded.appearance.skin, "silk");
    }

    #[test]
    fn settings_saved_before_appearance_default_to_amber_skin() {
        let s = Store::in_memory().unwrap();
        s.kv_set("settings", r#"{"persona":{"userName":"Павел","style":"warm"}}"#).unwrap();
        let cfg = s.settings();
        assert_eq!(cfg.appearance.skin, "amber");
        assert_eq!(cfg.persona.user_name, "Павел");
    }

    #[test]
    fn humour_level_from_before_the_slider_follows_the_manner() {
        let s = Store::in_memory().unwrap();
        s.kv_set("settings", r#"{"persona":{"style":"concise"}}"#).unwrap();
        assert_eq!(s.settings().persona.humor, 10);
        s.kv_set("settings", r#"{"persona":{"style":"witty"}}"#).unwrap();
        assert_eq!(s.settings().persona.humor, 65);
        s.kv_set("settings", r#"{"persona":{"style":"sarcastic","humor":90}}"#).unwrap();
        assert_eq!(s.settings().persona.humor, 90);
        s.kv_set("settings", r#"{"persona":{"style":"pirate","humor":30}}"#).unwrap();
        let p = s.settings().persona;
        assert_eq!((p.style.as_str(), p.humor), ("witty", 30));
        assert_eq!(Store::in_memory().unwrap().settings().persona.humor, 65);
    }

    #[test]
    fn unknown_skin_falls_back_to_amber() {
        let s = Store::in_memory().unwrap();
        s.kv_set("settings", r#"{"appearance":{"skin":"neon"}}"#).unwrap();
        assert_eq!(s.settings().appearance.skin, "amber");
        s.kv_set("settings", r#"{"appearance":{"skin":"pixel"}}"#).unwrap();
        assert_eq!(s.settings().appearance.skin, "pixel");
        // Removed looks (orb, ice, minimal) go back to the default.
        s.kv_set("settings", r#"{"appearance":{"skin":"orb"}}"#).unwrap();
        assert_eq!(s.settings().appearance.skin, "amber");
    }

    /// The looks the UI offers (`src/island/skins/types.ts`) and the ones the
    /// settings accept are the same.
    #[test]
    fn skin_ids_match_the_frontend() {
        let ts = include_str!("../../../src/island/skins/types.ts");
        let ids: Vec<&str> = ts.match_indices("id: \"").map(|(i, m)| ts[i + m.len()..].split('"').next().unwrap()).collect();
        assert_eq!(ids, super::settings::SKINS);
    }

    #[test]
    fn messages_roundtrip() {
        let s = Store::in_memory().unwrap();
        s.create_conversation("c1").unwrap();
        s.append_message("c1", &ChatMessage::text(Role::User, "привет"), None, None).unwrap();
        s.append_message("c1", &ChatMessage::tool_result("t1", "{}"), Some("Громкость"), Some(true)).unwrap();
        let m = s.messages("c1").unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].message.joined_text(), "привет");
        assert_eq!(m[1].tool_ok, Some(true));
        assert_eq!(s.latest_conversation().as_deref(), Some("c1"));
    }

    #[test]
    fn concurrent_timer_extensions_accumulate_and_cannot_reopen_finished_timers() {
        let store = Store::in_memory().unwrap();
        let due = Utc::now() + chrono::Duration::minutes(10);
        let id = store.add_reminder("timer", "timer", &due.to_rfc3339()).unwrap();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| store.extend_reminder(id, 60).unwrap());
            let second = scope.spawn(|| store.extend_reminder(id, 60).unwrap());
            assert!(first.join().unwrap());
            assert!(second.join().unwrap());
        });
        assert_eq!(store.open_reminders().unwrap()[0].due_at, (due + chrono::Duration::minutes(2)).to_rfc3339());
        assert!(store.finish_reminder(id).unwrap());
        assert!(!store.extend_reminder(id, 60).unwrap());
        assert!(store.open_reminders().unwrap().is_empty());
    }

    #[test]
    fn reminders_migration_preserves_legacy_rows_and_stores_repeat() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE reminders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                text TEXT NOT NULL,
                due_at TEXT NOT NULL,
                created_at TEXT NOT NULL,
                fired_at TEXT,
                done INTEGER NOT NULL DEFAULT 0
            );
            INSERT INTO reminders(kind, text, due_at, created_at)
            VALUES('reminder', 'старое', '2026-11-24T10:00:00Z', '2026-11-24T09:00:00Z');",
        )
        .unwrap();
        migrate_reminders(&conn).unwrap();
        // Idempotent second call.
        migrate_reminders(&conn).unwrap();
        let s = Store { conn: Mutex::new(conn), settings_cache: RwLock::new((0, None)) };
        let old = s.open_reminders().unwrap();
        assert_eq!(old.len(), 1);
        assert_eq!(old[0].text, "старое");
        assert_eq!(old[0].repeat, None);
        assert_eq!(old[0].runs, 0);

        let rule = crate::repeat::RepeatRule {
            kind: crate::repeat::RepeatKind::Weekdays,
            at: Some("09:00".into()),
            days: None,
            day: None,
            every_minutes: None,
            from: None,
            to: None,
            until: None,
            count: Some(5),
        };
        let id = s.add_reminder_with_repeat("reminder", "пить воду", "2026-11-25T04:00:00Z", Some(&rule)).unwrap();
        let list = s.open_reminders().unwrap();
        let added = list.iter().find(|r| r.id == id).unwrap();
        assert_eq!(added.repeat.as_ref(), Some(&rule));
        assert_eq!(added.repeat_label.as_deref(), Some("по будням в 09:00, 5 раз"));
        assert!(s.advance_reminder_if_due(id, "2026-11-25T04:00:00Z", "2026-11-26T04:00:00Z", 1).unwrap());
        let updated = s.open_reminders().unwrap().into_iter().find(|r| r.id == id).unwrap();
        assert_eq!(updated.due_at, "2026-11-26T04:00:00Z");
        assert_eq!(updated.runs, 1);
    }

    #[test]
    fn legacy_realtime_settings_json_deserializes_and_normalizes_to_local() {
        let store = Store::in_memory().unwrap();
        let legacy_json = r#"{
            "provider": { "mode": "" },
            "voice": {
                "enabled": true,
                "engine": "realtime",
                "realtimeUrl": "wss://dashscope-intl.aliyuncs.com/api-ws/v1/realtime",
                "model": "qwen3.8-omni-flash-realtime",
                "voice": "Katerina",
                "reuseLlmKey": true,
                "wakeWord": true
            }
        }"#;
        store.kv_set("settings", legacy_json).unwrap();
        let settings = store.settings();
        assert_eq!(settings.voice.engine, "local");
        assert!(settings.voice.wake_word);
    }

    #[test]
    fn messages_migration_backfills_is_user_text_and_is_idempotent() {
        use crate::ai::types::Part;

        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE conversations (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            CREATE TABLE messages (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
                payload TEXT NOT NULL,
                tool_title TEXT,
                tool_ok INTEGER,
                created_at TEXT NOT NULL
            );
            INSERT INTO conversations(id, created_at, updated_at)
            VALUES('c1', '2026-11-20T09:00:00Z', '2026-11-20T09:00:00Z');",
        )
        .unwrap();

        let user_msg = serde_json::to_string(&ChatMessage::text(Role::User, "привет")).unwrap();
        let assistant_msg = serde_json::to_string(&ChatMessage::text(Role::Assistant, "ответ")).unwrap();
        let tool_msg = serde_json::to_string(&ChatMessage::tool_result("t1", "{}")).unwrap();
        let tool_image_msg = serde_json::to_string(&ChatMessage {
            role: Role::User,
            parts: vec![
                Part::Text { text: "[tool-image] Изображения, полученные инструментами на этом шаге:".into() },
                Part::Image { data_url: "data:image/png;base64,AAAA".into() },
            ],
            tool_calls: vec![],
            tool_call_id: None,
        })
        .unwrap();
        let user_with_tool_title = serde_json::to_string(&ChatMessage::text(Role::User, "с заголовком")).unwrap();

        let samples: Vec<(&str, Option<&str>, Option<bool>, i32)> = vec![
            (&user_msg, None, None, 1),
            (&assistant_msg, None, None, 0),
            (&tool_msg, Some("Громкость"), Some(true), 0),
            (&tool_image_msg, None, None, 0),
            (&user_with_tool_title, Some("Ручной инструмент"), Some(true), 0),
        ];

        for (i, (payload, tool_title, tool_ok, _)) in samples.iter().enumerate() {
            conn.execute(
                "INSERT INTO messages(conversation_id, payload, tool_title, tool_ok, created_at) VALUES('c1', ?1, ?2, ?3, ?4)",
                params![payload, tool_title, tool_ok, format!("2026-11-20T09:00:0{i}Z")],
            )
            .unwrap();
        }

        migrate_messages(&conn).unwrap();
        // Idempotent second call.
        migrate_messages(&conn).unwrap();

        let mut stmt = conn
            .prepare("SELECT payload, tool_title, is_user_text FROM messages ORDER BY id")
            .unwrap();
        let rows: Vec<(String, Option<String>, i32)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        drop(stmt);

        assert_eq!(rows.len(), samples.len());
        for ((payload, tool_title, actual_flag), (_, _, _, expected_flag)) in rows.iter().zip(samples.iter()) {
            let legacy_pred = i32::from(
                tool_title.is_none()
                    && payload.contains("\"role\":\"user\"")
                    && !payload.contains("[tool-image]"),
            );
            assert_eq!(*actual_flag, *expected_flag);
            assert_eq!(*actual_flag, legacy_pred);
        }

        // Verify partial index was created.
        let index_exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'messages_user_text_created_at'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(index_exists, 1);

        // Verify Store::append_message populates is_user_text accurately on new inserts.
        let store = Store { conn: Mutex::new(conn), settings_cache: RwLock::new((0, None)) };
        store.append_message("c1", &ChatMessage::text(Role::User, "новое сообщение"), None, None).unwrap();
        store.append_message("c1", &ChatMessage::text(Role::Assistant, "ок"), None, None).unwrap();
        store
            .append_message(
                "c1",
                &ChatMessage {
                    role: Role::User,
                    parts: vec![
                        Part::Text { text: "[tool-image] скриншот".into() },
                        Part::Image { data_url: "data:image/jpeg;base64,BBBB".into() },
                    ],
                    tool_calls: vec![],
                    tool_call_id: None,
                },
                None,
                None,
            )
            .unwrap();

        let flags: Vec<i32> = store
            .with_conn(|c| {
                let mut st = c.prepare("SELECT is_user_text FROM messages ORDER BY id")?;
                let list = st.query_map([], |r| r.get::<_, i32>(0))?.filter_map(Result::ok).collect();
                Ok(list)
            })
            .unwrap();
        assert_eq!(flags, vec![1, 0, 0, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn settings_cache_avoids_sqlite_reads_and_refreshes_on_save() {
        let s = Store::in_memory().unwrap();
        let initial = s.settings();
        assert_eq!(initial.mentor.short_minutes, 10);

        // Mutate the underlying SQLite row directly without going through save_settings/kv_set
        // and verify settings() serves the cached value without locking/reading SQLite.
        s.with_conn(|conn| {
            conn.execute(
                "INSERT INTO kv(key, value) VALUES('settings', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![r#"{"mentor":{"shortMinutes":99}}"#],
            )?;
            // Calling settings() while conn is locked also proves cache hits do not acquire conn.
            let cached = s.settings();
            assert_eq!(cached.mentor.short_minutes, 10);
            Ok(())
        })
        .unwrap();

        // save_settings persists to SQLite and immediately refreshes the cache with normalized values.
        let mut next = initial;
        next.mentor.short_minutes = 25;
        next.appearance.skin = "unknown-skin".into();
        s.save_settings(&next).unwrap();

        let refreshed = s.settings();
        assert_eq!(refreshed.mentor.short_minutes, 25);
        assert_eq!(refreshed.appearance.skin, "amber");
    }
}
