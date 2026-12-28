// Grouped Settings navigation IA and live sidebar filtering.

import type { IconName } from "../ui/Icon";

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
  | "mcp";

export type NavGroupId = "core" | "automation" | "integrations" | "data";

export interface NavSection {
  id: Section;
  group: NavGroupId;
  label: string;
  icon: IconName;
  hint: string;
  keywords?: readonly string[];
}

export interface NavGroup {
  id: NavGroupId;
  label: string;
  sections: NavSection[];
}

export const NAV_GROUPS: readonly { id: NavGroupId; label: string }[] = [
  { id: "core", label: "Основы" },
  { id: "automation", label: "Автоматизация" },
  { id: "integrations", label: "Интеграции" },
  { id: "data", label: "Данные" },
];

export const SECTIONS: readonly NavSection[] = [
  // Основы (Core)
  {
    id: "model",
    group: "core",
    label: "Режим работы",
    icon: "bolt",
    hint: "Где работает модель и куда отправляется речь.",
    keywords: ["модель", "провайдер", "офлайн", "облако", "ollama", "gemini", "ключи", "пакет"],
  },
  {
    id: "voice",
    group: "core",
    label: "Голос",
    icon: "mic",
    hint: "Как Джарвис говорит и как слышит.",
    keywords: ["озвучка", "tts", "микрофон", "динамики", "устройства", "речь", "пакет", "разговор", "скорость"],
  },
  {
    id: "general",
    group: "core",
    label: "Основное",
    icon: "settings",
    hint: "Запуск, обновления и сочетания клавиш.",
    keywords: ["автозапуск", "горячие клавиши", "анимация", "обновления", "журнал"],
  },
  {
    id: "persona",
    group: "core",
    label: "Характер",
    icon: "chat",
    hint: "Облик, обращение и манера разговора.",
    keywords: ["облик", "скин", "юмор", "мимика", "имя", "обращение"],
  },

  // Автоматизация (Automation)
  {
    id: "behaviour",
    group: "automation",
    label: "Самостоятельность",
    icon: "target",
    hint: "Что Джарвис делает сам и для чего спрашивает разрешение.",
    keywords: ["автопилот", "разрешения", "курсор", "сводка дня", "проекты"],
  },
  {
    id: "skills",
    group: "automation",
    label: "Сценарии и навыки",
    icon: "book",
    hint: "Быстрые сценарии в один клик и пошаговые навыки, которым учится Джарвис.",
    keywords: ["сценарии", "навыки", "рутины", "плейбук", "инструкции", "обучение", "markdown"],
  },

  // Интеграции (Integrations)
  {
    id: "mentor",
    group: "integrations",
    label: "Наставник",
    icon: "timer",
    hint: "Короткие видео по минутам, а польза — в награду.",
    keywords: ["фокус", "youtube", "контроль", "привычки"],
  },
  {
    id: "calendar",
    group: "integrations",
    label: "Календарь",
    icon: "calendar",
    hint: "Планировщик и синхронизация с Google Календарём.",
    keywords: ["планировщик", "расписание", "google", "события"],
  },
  {
    id: "telegram",
    group: "integrations",
    label: "Telegram",
    icon: "send",
    hint: "Свой бот: план утром, итог вечером, Джарвис с телефона.",
    keywords: ["бот", "телеграм", "уведомления", "телефон"],
  },
  {
    id: "mcp",
    group: "integrations",
    label: "Подключения",
    icon: "globe",
    hint: "Инструменты других программ по протоколу MCP.",
    keywords: ["mcp", "серверы", "инструменты", "home assistant", "интеграции"],
  },

  // Данные (Data & Privacy)
  {
    id: "privacy",
    group: "data",
    label: "Приватность",
    icon: "eye",
    hint: "Что можно видеть и что хранить на этом компьютере.",
    keywords: ["экран", "буфер обмена", "пароли", "история", "безопасность"],
  },
  {
    id: "memory",
    group: "data",
    label: "Память",
    icon: "clipboard",
    hint: "Что Джарвис помнит о вас. Любую запись можно стереть.",
    keywords: ["факты", "уроки", "второй мозг", "задачи", "история"],
  },
];

export function filterNavGroups(query: string): NavGroup[] {
  const q = query.trim().toLowerCase();
  const groups: NavGroup[] = [];
  for (const g of NAV_GROUPS) {
    const sections = SECTIONS.filter((s) => {
      if (s.group !== g.id) return false;
      if (!q) return true;
      if (s.label.toLowerCase().includes(q)) return true;
      if (s.hint.toLowerCase().includes(q)) return true;
      if (g.label.toLowerCase().includes(q)) return true;
      return (s.keywords ?? []).some((k) => k.toLowerCase().includes(q));
    });
    if (sections.length > 0) {
      groups.push({ id: g.id, label: g.label, sections });
    }
  }
  return groups;
}
