export type Section =
  | "general"
  | "model"
  | "voice"
  | "persona"
  | "behaviour"
  | "mentor"
  | "calendar"
  | "telegram"
  | "privacy"
  | "memory"
  | "skills"
  | "widgets"
  | "mcp";

export const SECTION_IDS: readonly Section[] = [
  "general",
  "model",
  "voice",
  "persona",
  "behaviour",
  "mentor",
  "calendar",
  "telegram",
  "privacy",
  "memory",
  "skills",
  "widgets",
  "mcp",
];

const SECTION_SET: ReadonlySet<string> = new Set(SECTION_IDS);

const SECTION_KEYWORDS: Record<Section, readonly string[]> = {
  model: [
    "ai",
    "llm",
    "ollama",
    "gemini",
    "chatgpt",
    "codex",
    "antigravity",
    "helium",
    "хелиум",
    "claude",
    "anthropic",
    "аккаунт",
    "подписка",
    "deepseek",
    "cloud",
    "api",
    "key",
    "local",
    "offline",
    "модель",
    "ии",
    "ключ",
    "облако",
    "локально",
    "офлайн",
  ],
  voice: [
    "скорость",
    "динамики",
    "разговор",
    "tts",
    "stt",
    "mic",
    "microphone",
    "speech",
    "audio",
    "wake",
    "микрофон",
    "речь",
    "озвучка",
    "звук",
    "активация",
  ],
  general: [
    "журнал",
    "диагностика",
    "поддержка",
    "hotkey",
    "shortcut",
    "autostart",
    "startup",
    "update",
    "motion",
    "горячие",
    "клавиши",
    "автозапуск",
    "обновления",
    "анимации",
  ],
  persona: [
    "облик",
    "обращение",
    "характер",
    "skin",
    "theme",
    "appearance",
    "style",
    "humor",
    "name",
    "eyes",
    "внешний вид",
    "скин",
    "юмор",
    "имя",
    "стиль",
    "глаза",
  ],
  behaviour: [
    "автопилот",
    "второй курсор",
    "сводка дня",
    "папки проектов",
    "autonomy",
    "permissions",
    "confirm",
    "tools",
    "safety",
    "разрешения",
    "подтверждение",
    "автономность",
    "действия",
  ],
  mentor: [
    "focus",
    "timer",
    "shorts",
    "youtube",
    "reels",
    "budget",
    "фокус",
    "таймер",
    "видео",
    "лимит",
    "перезагрузка",
  ],
  calendar: ["google", "planner", "schedule", "events", "sync", "расписание", "события", "синхронизация", "гугл"],
  telegram: ["bot", "phone", "mobile", "chat", "бот", "телефон", "телеграм", "сообщения"],
  privacy: [
    "буфер обмена",
    "пароли",
    "снимки экрана",
    "screen",
    "capture",
    "data",
    "security",
    "экран",
    "данные",
    "безопасность",
    "хранение",
  ],
  memory: [
    "задачи",
    "facts",
    "lessons",
    "brain",
    "notes",
    "history",
    "факты",
    "уроки",
    "второй мозг",
    "заметки",
    "история",
  ],
  skills: ["навыки", "рутины", "instructions", "prompts", "workflows", "инструкции", "сценарии", "умения"],
  widgets: ["обзор", "остров", "рабочий стол", "плитки", "часы", "погода", "заметка", "плеер", "desktop", "tiles"],
  mcp: ["integrations", "plugins", "servers", "home assistant", "интеграции", "серверы", "плагины", "умный дом"],
};

function normalizeSearchText(value: string): string {
  return value.trim().toLowerCase().replace(/ё/g, "е");
}

export function parseSectionParam(value: unknown): Section | null {
  if (typeof value !== "string") return null;
  const normalized = value.trim().toLowerCase();
  return SECTION_SET.has(normalized) ? (normalized as Section) : null;
}

export function resolveInitialSection(search: string, fallback: Section = "model"): Section {
  if (!search) return fallback;
  const params = new URLSearchParams(search);
  return parseSectionParam(params.get("section")) ?? fallback;
}

export function filterSections<T extends { id: Section; label: string; hint: string }>(
  sections: readonly T[],
  query: string,
): T[] {
  const normalized = normalizeSearchText(query);
  if (!normalized) return [...sections];
  const tokens = normalized.split(/\s+/).filter(Boolean);
  return sections.filter((section) => {
    const haystack = [section.id, section.label, section.hint, ...(SECTION_KEYWORDS[section.id] ?? [])]
      .map(normalizeSearchText)
      .join(" ");
    return tokens.every((token) => haystack.includes(token));
  });
}
