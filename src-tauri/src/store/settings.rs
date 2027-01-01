//! User settings, persisted as one JSON document in SQLite. Unknown or
//! missing fields fall back to defaults so older settings keep loading.

use serde::{Deserialize, Serialize};

/// Known OpenAI-compatible endpoints. Jarvis Cloud (DeepSeek Flash with
/// the project's key, no setup) is the default agent.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub needs_key: bool,
    /// Sends `enable_thinking: false` (DashScope hybrid-thinking models).
    pub dashscope: bool,
}

pub const PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "jarvis-cloud",
        label: "Jarvis Cloud — по подписке, без ключа",
        base_url: crate::cloud::API,
        default_model: "deepseek-flash",
        needs_key: false,
        dashscope: false,
    },
    ProviderPreset {
        id: "deepseek",
        label: "DeepSeek V4.1 Flash",
        base_url: "https://api.deepseek.com/v1",
        default_model: "deepseek-flash",
        needs_key: true,
        dashscope: false,
    },
    ProviderPreset {
        id: "gemini",
        label: "Google Gemini — свой ключ AI Studio",
        base_url: crate::ai::gemini::OPENAI_BASE,
        default_model: "gemini-helium",
        needs_key: true,
        dashscope: false,
    },
    ProviderPreset {
        id: "chatgpt",
        label: "ChatGPT — своя подписка",
        base_url: crate::ai::chatgpt::BASE,
        default_model: crate::ai::chatgpt::DEFAULT_MODEL,
        needs_key: false,
        dashscope: false,
    },
    ProviderPreset {
        id: "antigravity",
        label: "Gemini — свой аккаунт Google (Antigravity)",
        base_url: crate::ai::antigravity::BASE,
        default_model: crate::ai::antigravity::DEFAULT_MODEL,
        needs_key: false,
        dashscope: false,
    },
    ProviderPreset {
        id: "anthropic",
        label: "Claude — свой ключ Claude Console",
        base_url: crate::ai::anthropic::BASE,
        default_model: crate::ai::anthropic::DEFAULT_MODEL,
        needs_key: true,
        dashscope: false,
    },
    ProviderPreset {
        id: "auto",
        label: "Авто — Gemini с ключом, иначе Jarvis Cloud",
        base_url: crate::cloud::API,
        default_model: "deepseek-flash",
        needs_key: false,
        dashscope: false,
    },
    ProviderPreset {
        id: "dashscope-intl",
        label: "Qwen — Model Studio, Сингапур",
        base_url: "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
        default_model: "qwen3.8-flash",
        needs_key: true,
        dashscope: true,
    },
    ProviderPreset {
        id: "dashscope-us",
        label: "Qwen — Model Studio, США",
        base_url: "https://dashscope-us.aliyuncs.com/compatible-mode/v1",
        default_model: "qwen3.8-flash",
        needs_key: true,
        dashscope: true,
    },
    ProviderPreset {
        id: "dashscope-cn",
        label: "Qwen — Model Studio, Пекин",
        base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        default_model: "qwen3.8-flash",
        needs_key: true,
        dashscope: true,
    },
    ProviderPreset {
        id: "openai",
        label: "OpenAI",
        base_url: "https://api.openai.com/v1",
        default_model: "",
        needs_key: true,
        dashscope: false,
    },
    ProviderPreset {
        id: "openrouter",
        label: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        default_model: "",
        needs_key: true,
        dashscope: false,
    },
    ProviderPreset {
        id: "ollama",
        label: "Ollama (локально)",
        base_url: "http://localhost:11434/v1",
        default_model: "",
        needs_key: false,
        dashscope: false,
    },
    ProviderPreset {
        id: "lmstudio",
        label: "LM Studio (локально)",
        base_url: "http://localhost:1234/v1",
        default_model: "",
        needs_key: false,
        dashscope: false,
    },
    ProviderPreset {
        id: "custom",
        label: "Другой OpenAI-совместимый",
        base_url: "",
        default_model: "",
        needs_key: true,
        dashscope: false,
    },
];

pub fn preset(id: &str) -> &'static ProviderPreset {
    PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[0])
}

/// Presets that point at a user-hosted or local OpenAI-compatible server
/// rather than a known cloud API.
pub fn is_local_or_custom(preset_id: &str) -> bool {
    matches!(preset_id, "ollama" | "lmstudio" | "custom")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderSettings {
    /// Empty for installations configured before the mode selector.
    pub mode: String,
    pub preset: String,
    /// Overrides the preset URL (workspace domains, custom gateways).
    pub base_url: String,
    pub model: String,
    /// Model used when a request carries images; empty = same as `model`.
    pub vision_model: String,
    pub temperature: f32,
    /// Tried in order when the main model is unavailable.
    pub fallbacks: Vec<FallbackModel>,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        let p = preset("auto");
        ProviderSettings {
            mode: String::new(),
            preset: p.id.into(),
            base_url: String::new(),
            model: p.default_model.into(),
            vision_model: String::new(),
            temperature: 0.3,
            fallbacks: vec![FallbackModel {
                preset: "jarvis-cloud".into(),
                model: "deepseek-flash".into(),
            }],
        }
    }
}

impl ProviderSettings {
    pub fn effective_base_url(&self) -> String {
        let url = if self.base_url.trim().is_empty() {
            preset(&self.preset).base_url
        } else {
            self.base_url.trim()
        };
        url.trim_end_matches('/').to_string()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    pub enabled: bool,
    /// "auto": Gemini Live with a Gemini key, otherwise local voice.
    /// "local": recognition on this PC + the chat model + neural speech.
    /// "gemini-live": a live speech-to-speech call with Gemini (own key).
    pub engine: String,
    /// Gemini Live model and its voice (`voice::gemini_live`).
    pub live_model: String,
    pub live_voice: String,
    /// Recogniser: "tinyasr" (fast) or "gigaam-v4" (precise).
    pub stt_model: String,
    /// Language TinyASR listens in: "ru", "en" or "uk".
    pub stt_language: String,
    /// Voice id from `voice::tts::voices()`; empty = the online voice.
    pub tts_voice: String,
    /// Speaking rate, 0.5–2.0.
    pub tts_rate: f32,
    /// Automatically read assistant chat replies aloud via TTS.
    pub auto_speak_replies: bool,
    /// Keep the microphone open and start a conversation on «Джарвис…».
    pub wake_word: bool,
    pub input_device: String,
    pub output_device: String,
    /// Make playing apps quieter while JARVIS listens and talks.
    pub duck_media: bool,
    /// Detect circling the cursor twice around a screen area while talking and
    /// attach that region to the spoken request. Off unless switched on.
    pub circle_to_ask: bool,
    /// Microphone sensitivity mode: "auto" (speech-gated AGC) or "manual".
    pub mic_gain_mode: String,
    /// Manual microphone boost in dB (-6..=30) when `mic_gain_mode == "manual"`.
    pub mic_gain_db: f32,
    /// Noise suppression mode: "off", "auto" (default), or "strong".
    pub noise_suppression: String,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        VoiceSettings {
            enabled: true,
            engine: "auto".into(),
            live_model: crate::voice::gemini_live::DEFAULT_MODEL.into(),
            live_voice: "Charon".into(),
            stt_model: crate::voice::models::TINY.into(),
            stt_language: "ru".into(),
            tts_voice: String::new(),
            tts_rate: 1.1,
            auto_speak_replies: false,
            wake_word: false,
            input_device: String::new(),
            output_device: String::new(),
            duck_media: true,
            circle_to_ask: false,
            mic_gain_mode: "auto".into(),
            mic_gain_db: 0.0,
            noise_suppression: "auto".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ShortcutSettings {
    pub workspace: String,
    pub voice: String,
    /// The clipboard history. Win+V belongs to Windows.
    pub clipboard: String,
    /// Select a screen area and ask JARVIS about it.
    pub area: String,
}

impl Default for ShortcutSettings {
    fn default() -> Self {
        // Ctrl+Alt+Space is commonly taken (IME switchers, launchers).
        ShortcutSettings {
            workspace: "Ctrl+Alt+J".into(),
            voice: "Ctrl+Alt+K".into(),
            clipboard: "Ctrl+Alt+V".into(),
            area: "Ctrl+Alt+A".into(),
        }
    }
}

/// Clipboard history (Settings → Приватность). Everything stays on this PC.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClipboardSettings {
    /// Record what is copied. Off: the clipboard is not even read.
    pub enabled: bool,
    /// Unpinned entries kept.
    pub max_items: u32,
    /// Days an unpinned entry is kept; 0 keeps it until the limit pushes it out.
    pub keep_days: u32,
    /// Skip text that looks like a password, token or card number.
    pub skip_secrets: bool,
    /// Parts of program names whose copies are never recorded.
    pub ignored_apps: Vec<String>,
}

impl Default for ClipboardSettings {
    fn default() -> Self {
        ClipboardSettings {
            enabled: true,
            max_items: 100,
            keep_days: 7,
            skip_secrets: true,
            ignored_apps: crate::clips::privacy::DEFAULT_IGNORED_APPS
                .iter()
                .map(|s| s.to_string())
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrivacySettings {
    pub store_history: bool,
    /// Allow the agent to take screenshots when a task needs them.
    pub allow_screen: bool,
    /// Allow the agent to read the clipboard without asking each time.
    pub allow_clipboard_read: bool,
}

impl Default for PrivacySettings {
    fn default() -> Self {
        PrivacySettings {
            store_history: true,
            allow_screen: true,
            allow_clipboard_read: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentSettings {
    pub max_steps: u32,
    /// Ask before moderate-risk actions (file edits, coding agents, closing windows).
    pub confirm_moderate: bool,
    /// «Полное управление»: act without asking, except for what cannot be
    /// taken back or leaves the PC (see `Agent::still_confirmed`).
    pub full_control: bool,
    /// Folders the user works in; used to resolve "my project".
    pub project_roots: Vec<String>,
    /// After a long multi-step task succeeds, offer in one line to save it as a skill.
    pub learn_skills: bool,
    /// Learn from use: lessons the agent infers, habits, the daily review of
    /// conversations (`learn::reflect`).
    pub self_learning: bool,
    /// Show JARVIS's own non-disruptive virtual cursor while automating UI.
    #[serde(default = "default_true")]
    pub virtual_cursor: bool,
    /// The first reply of the day opens with today's plan (`crate::brief`).
    #[serde(default = "default_true")]
    pub morning_brief: bool,
}

fn default_true() -> bool {
    true
}

impl Default for AgentSettings {
    fn default() -> Self {
        AgentSettings {
            max_steps: 32,
            confirm_moderate: true,
            full_control: false,
            project_roots: Vec::new(),
            learn_skills: true,
            self_learning: true,
            virtual_cursor: true,
            morning_brief: true,
        }
    }
}

/// How JARVIS talks to the user (Settings → Характер).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersonaSettings {
    /// What JARVIS calls the user; empty = no name.
    pub user_name: String,
    /// "ty" or "vy".
    pub address: String,
    /// One of [`STYLES`]: "witty", "sarcastic", "playful", "warm" or "concise".
    pub style: String,
    /// How much JARVIS jokes, 0–100 (like TARS's humour setting).
    #[serde(default = "unset_humor")]
    pub humor: u8,
}

/// Settings saved before the humour slider read as «unset» (see `normalize`).
fn unset_humor() -> u8 {
    u8::MAX
}

/// Manners of speech Settings → Характер offers; the first is the default.
pub const STYLES: [&str; 5] = ["witty", "sarcastic", "playful", "warm", "concise"];

impl Default for PersonaSettings {
    fn default() -> Self {
        PersonaSettings {
            user_name: String::new(),
            address: "ty".into(),
            style: "witty".into(),
            humor: 65,
        }
    }
}

impl PersonaSettings {
    /// An unknown manner becomes the default; settings from before the
    /// humour slider get the level that matches the manner chosen then.
    pub fn normalize(&mut self) {
        if !STYLES.contains(&self.style.as_str()) {
            self.style = STYLES[0].into();
        }
        if self.humor > 100 {
            self.humor = match self.style.as_str() {
                "concise" => 10,
                "warm" => 40,
                _ => 65,
            };
        }
    }
}

/// Looks of JARVIS's eyes the UI knows; the first one is the default.
pub const SKINS: [&str; 9] = [
    "octopus", "fox", "whale", "mushroom", "cactus", "moon", "amber", "pixel", "mercury",
];

/// Light or dark for the chat and the settings; the first follows Windows.
pub const THEMES: [&str; 3] = ["system", "light", "dark"];

/// Widgets on the island: cards, without their cards, or none at all.
pub const BOARDS: [&str; 3] = ["cards", "bare", "hidden"];

/// Visual look of JARVIS's eyes and matching island accent (Settings → Характер).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppearanceSettings {
    /// One of [`SKINS`]; anything else falls back to the default on load.
    pub skin: String,
    /// One of [`THEMES`].
    pub theme: String,
    /// One of [`BOARDS`].
    pub board: String,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        AppearanceSettings {
            skin: SKINS[0].into(),
            theme: THEMES[0].into(),
            board: BOARDS[0].into(),
        }
    }
}

impl AppearanceSettings {
    /// Replaces an unknown look (a newer or hand-edited file) with the default.
    pub fn normalize(&mut self) {
        if !SKINS.contains(&self.skin.as_str()) {
            self.skin = SKINS[0].into();
        }
        if !THEMES.contains(&self.theme.as_str()) {
            self.theme = THEMES[0].into();
        }
        if !BOARDS.contains(&self.board.as_str()) {
            self.board = BOARDS[0].into();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateSettings {
    /// Look for a new version on GitHub soon after start and every six hours.
    pub auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings { auto_check: true }
    }
}

/// The planner window and Google Calendar (Settings → Календарь).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlannerSettings {
    /// Working hours, "HH:MM": «Спланировать день» puts deep work inside them.
    pub work_start: String,
    pub work_end: String,
    /// The hour the day and week views scroll to.
    pub day_start_hour: u32,
    /// OAuth client of the user's own Google Cloud project («Desktop app»).
    pub google_client_id: String,
    /// "primary" or a calendar id.
    pub google_calendar_id: String,
    /// Minutes before an event the island shows it (with «Начать фокус»); 0 = off.
    pub island_remind: u32,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        PlannerSettings {
            work_start: "09:00".into(),
            work_end: "18:00".into(),
            day_start_hour: 8,
            google_client_id: String::new(),
            google_calendar_id: "primary".into(),
            island_remind: 10,
        }
    }
}

/// Words that make a YouTube video «learning» rather than distraction.
pub const LEARNING_WORDS: &[&str] = &[
    "урок",
    "курс",
    "лекци",
    "обучени",
    "разбор",
    "туториал",
    "для начинающих",
    "как сделать",
    "tutorial",
    "course",
    "lecture",
    "lesson",
    "learn",
    "explained",
    "how to",
    "crash course",
    "программирован",
    "programming",
    "coding",
    "rust",
    "javascript",
    "typescript",
    "python",
    "react",
    "алгоритм",
    "algorithm",
    "leetcode",
    "system design",
    "собеседован",
    "interview",
    "english",
    "английск",
    "grammar",
    "грамматик",
    "vocabulary",
    "ielts",
    "toefl",
    "тренировк",
    "workout",
    "упражнени",
    "растяжк",
    "stretching",
];

/// The mentor (Settings → Наставник): short videos are limited, growth is
/// rewarded.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MentorSettings {
    /// Watch short videos and close them once the day's minutes are spent.
    pub guard: bool,
    /// Minutes of TikTok, Shorts, Reels and VK clips a day.
    pub short_minutes: u32,
    /// Minutes of ordinary YouTube a day (learning videos are not counted).
    pub youtube_minutes: u32,
    /// Growth earns extra minutes: a feed set, a workout, a focus session.
    pub earn: bool,
    /// During focus and work, study or project blocks short videos close at once.
    pub strict_focus: bool,
    /// Say it aloud when stepping in.
    pub speak: bool,
    /// What the user grows in: "code", "english", "mind", "body", "projects".
    pub tracks: Vec<String>,
    /// A YouTube title with one of these is learning.
    pub learning_words: Vec<String>,
    /// Quiet hours, "HH:MM" (short videos close at once); empty = off.
    pub night_from: String,
    pub night_to: String,
    /// «Если потянет в короткие видео, то я …»: the user's own plan, shown back.
    pub if_then: String,
}

impl Default for MentorSettings {
    fn default() -> Self {
        MentorSettings {
            // Off until asked for: a window nobody switched on that closes
            // videos is a surprise, not help (Настройки → Наставник).
            guard: false,
            short_minutes: 10,
            youtube_minutes: 30,
            earn: true,
            strict_focus: true,
            speak: true,
            tracks: ["code", "english", "mind", "body", "projects"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            learning_words: LEARNING_WORDS.iter().map(|s| s.to_string()).collect(),
            night_from: String::new(),
            night_to: String::new(),
            if_then: String::new(),
        }
    }
}

/// The Telegram bot (Settings → Telegram). The token is in the key store.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TelegramSettings {
    pub enabled: bool,
    /// The one chat the bot serves (bound with «/start CODE»); 0 = none yet.
    pub chat_id: i64,
    pub bot_username: String,
    /// Morning plan and evening review, "HH:MM"; empty = off.
    pub morning: String,
    pub evening: String,
    /// Minutes before an event to remind about it; 0 = off.
    pub remind_before: u32,
    /// Plain messages go to JARVIS as requests.
    pub agent: bool,
}

impl Default for TelegramSettings {
    fn default() -> Self {
        TelegramSettings {
            enabled: true,
            chat_id: 0,
            bot_username: String::new(),
            morning: "08:30".into(),
            evening: "21:30".into(),
            remind_before: 10,
            agent: true,
        }
    }
}

/// First-run «Знакомство» flow state.
pub const ONBOARDING_VERSION: u32 = 1;
/// Stop auto-opening after this many «позже» closes.
pub const ONBOARDING_MAX_DISMISSALS: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct OnboardingSettings {
    /// Completed (or permanently hidden).
    pub done: bool,
    /// Flow version completed; 0 = not completed yet.
    pub version: u32,
    /// How many times the user closed the window as «позже».
    pub dismissed_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub provider: ProviderSettings,
    pub voice: VoiceSettings,
    pub persona: PersonaSettings,
    pub appearance: AppearanceSettings,
    pub shortcuts: ShortcutSettings,
    pub privacy: PrivacySettings,
    pub clipboard: ClipboardSettings,
    pub agent: AgentSettings,
    pub launch_at_startup: bool,
    pub reduce_motion: bool,
    pub updates: UpdateSettings,
    pub planner: PlannerSettings,
    pub mentor: MentorSettings,
    pub telegram: TelegramSettings,
    pub onboarding: OnboardingSettings,
    pub brain: BrainSettings,
}

impl Settings {
    pub fn local_mode(&self) -> bool {
        self.provider.mode == "local"
    }

    pub fn local_speech_only(&self) -> bool {
        self.local_mode() || is_compact_offline_model(&self.provider.model)
    }

    /// Bring voice choices saved by earlier versions to the ones that exist.
    pub fn migrate_voice(&mut self) {
        let v = &mut self.voice;
        if ![crate::voice::models::TINY, crate::voice::models::PRECISE]
            .contains(&v.stt_model.as_str())
        {
            v.stt_model = crate::voice::models::TINY.into();
        }
        if !crate::voice::stt::LANGUAGES.contains(&v.stt_language.as_str()) {
            v.stt_language = "ru".into();
        }
        v.tts_voice = crate::voice::tts::current_voice(&v.tts_voice);
    }

    pub fn apply_mode(&mut self) {
        match self.provider.mode.as_str() {
            "cloud" => {
                self.provider.preset = "jarvis-cloud".into();
                self.provider.base_url.clear();
                self.provider.model = preset("jarvis-cloud").default_model.into();
                self.provider.vision_model.clear();
                self.provider
                    .fallbacks
                    .retain(|fb| fb.preset != "jarvis-cloud" && fb.preset != "auto");
                self.voice.engine = "local".into();
                if self.voice.tts_voice.is_empty() {
                    self.voice.tts_voice = crate::voice::tts::default_voice();
                }
            }
            "own" => {
                self.provider
                    .fallbacks
                    .retain(|fb| fb.preset != "jarvis-cloud" && fb.preset != "auto");
                if self.voice.engine != "gemini-live" {
                    self.voice.engine = "local".into();
                }
            }
            "local" => {
                self.provider.fallbacks.clear();
                self.voice.engine = "local".into();
                if self.voice.tts_voice.is_empty()
                    || crate::voice::tts::is_cloud_voice(&self.voice.tts_voice)
                {
                    self.voice.tts_voice = "local:auto".into();
                }
            }
            _ => {}
        }
    }
}

/// «Второй мозг»: the user's notes folder (`crate::brain`).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct BrainSettings {
    pub enabled: bool,
    /// Absolute path of the notes folder; empty = off.
    pub root: String,
}

/// A model to switch to when the main one is unavailable (limit, bad key,
/// provider down). Only presets whose key is known can serve: Jarvis Cloud,
/// Gemini (own key), local servers, or the main provider's other models.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct FallbackModel {
    pub preset: String,
    pub model: String,
}

/// Compact offline models installed and parameterized by JARVIS itself.
/// Manual Ollama/LM Studio model names keep the full agent: users can choose
/// them deliberately, while these profiles promise a small reliable offline mode.
pub fn is_compact_offline_model(model: &str) -> bool {
    let m = model.trim().to_lowercase();
    m.starts_with("jarvis-qwen") || is_trained_model(&m)
}

/// The model trained for JARVIS (`training/`), under the name it is given in
/// Ollama. It has learned more tools than the other small ones.
pub fn is_trained_model(model: &str) -> bool {
    model.trim().to_lowercase().starts_with("jarvis-gemma")
}

/// The trained model of the fourth lesson and later: it reads the short prompt
/// of `agent/light.rs`. The ones before it do not know that form.
pub fn is_light_model(model: &str) -> bool {
    model.trim().to_lowercase().starts_with("jarvis-gemma-lite")
}

/// Whether the first-run «Знакомство» window should open on island start.
/// Existing users who already set a persona name or have saved memories are
/// treated as done so they are never interrupted.
pub fn should_auto_open_onboarding(settings: &Settings, memories_count: usize) -> bool {
    if settings.onboarding.done {
        return false;
    }
    if settings.onboarding.dismissed_count >= ONBOARDING_MAX_DISMISSALS {
        return false;
    }
    if !settings.persona.user_name.trim().is_empty() {
        return false;
    }
    if memories_count > 0 {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_settings_json_defaults_onboarding() {
        let s: Settings = serde_json::from_str(r#"{"persona":{"userName":""}}"#).unwrap();
        assert!(!s.onboarding.done);
        assert_eq!(s.onboarding.version, 0);
        assert_eq!(s.onboarding.dismissed_count, 0);
        assert!(should_auto_open_onboarding(&s, 0));
    }

    #[test]
    fn onboarding_trigger_skips_configured_and_dismissed_users() {
        let mut s = Settings::default();
        assert!(should_auto_open_onboarding(&s, 0));

        // Existing memories mean an established user.
        assert!(!should_auto_open_onboarding(&s, 1));

        // Non-empty persona name means an established user; whitespace alone does not.
        s.persona.user_name = "   ".into();
        assert!(should_auto_open_onboarding(&s, 0));
        s.persona.user_name = "Алексей".into();
        assert!(!should_auto_open_onboarding(&s, 0));
        s.persona.user_name.clear();

        // Closing as «позже» once stops auto-opening on later launches.
        s.onboarding.dismissed_count = 0;
        assert!(should_auto_open_onboarding(&s, 0));
        s.onboarding.dismissed_count = 1;
        assert!(!should_auto_open_onboarding(&s, 0));

        // Completed never auto-opens again.
        s.onboarding.dismissed_count = 0;
        s.onboarding.done = true;
        assert!(!should_auto_open_onboarding(&s, 0));
    }

    #[test]
    fn compact_offline_models_are_only_jarvis_managed_qwen_profiles() {
        assert!(is_compact_offline_model("jarvis-qwen3.5:2b"));
        assert!(is_compact_offline_model(" jarvis-qwen3.5:0.8b "));
        assert!(!is_compact_offline_model("qwen3.5:2b"));
        assert!(!is_compact_offline_model("jarvis-llama"));
        assert!(is_compact_offline_model("jarvis-gemma") && is_trained_model("jarvis-gemma:e2b"));
        assert!(!is_trained_model("jarvis-qwen3.5:2b"));
        assert!(
            is_light_model("jarvis-gemma-lite:latest") && is_trained_model("jarvis-gemma-lite")
        );
        assert!(!is_light_model("jarvis-gemma-slim4") && !is_light_model("jarvis-gemma"));
    }

    #[test]
    fn cloud_apply_mode_preserves_non_cloud_fallbacks_and_drops_self_fallback() {
        let mut s = Settings::default();
        s.provider.mode = "cloud".into();
        s.provider.fallbacks = vec![
            FallbackModel {
                preset: "jarvis-cloud".into(),
                model: "deepseek-flash".into(),
            },
            FallbackModel {
                preset: "auto".into(),
                model: String::new(),
            },
            FallbackModel {
                preset: "ollama".into(),
                model: "qwen3.5:2b".into(),
            },
        ];
        s.apply_mode();
        assert_eq!(
            s.provider.fallbacks,
            vec![FallbackModel {
                preset: "ollama".into(),
                model: "qwen3.5:2b".into()
            }]
        );
    }

    #[test]
    fn old_settings_json_without_learn_skills_defaults_to_true() {
        let legacy = r#"{"agent":{"maxSteps":24,"confirmModerate":true,"fullControl":false,"projectRoots":[]}}"#;
        let parsed: Settings = serde_json::from_str(legacy).unwrap();
        assert!(parsed.agent.learn_skills);
    }
}
