// The pages of Settings. A page is one entry on the left; the sections inside
// it are its tabs. Section ids are also deep links (`?section=`, the tray, the
// agent), so they stay even when a page changes its name.

import type { IconName } from "../ui/Icon";
import type { Section } from "./settingsNavigation";

export interface NavSection {
  id: Section;
  label: string;
  hint: string;
}

export interface NavPage {
  id: "jarvis" | "voice" | "model" | "actions" | "services" | "data" | "system";
  label: string;
  icon: IconName;
  sections: readonly Section[];
}

export const PAGES: readonly NavPage[] = [
  { id: "jarvis", label: "Джарвис", icon: "chat", sections: ["persona"] },
  { id: "voice", label: "Голос", icon: "mic", sections: ["voice"] },
  { id: "model", label: "Модель", icon: "bolt", sections: ["model"] },
  { id: "actions", label: "Действия", icon: "target", sections: ["behaviour", "skills", "widgets"] },
  { id: "services", label: "Подключения", icon: "globe", sections: ["mcp", "calendar", "telegram", "mentor"] },
  { id: "data", label: "Память и данные", icon: "clipboard", sections: ["memory", "privacy"] },
  { id: "system", label: "Система", icon: "settings", sections: ["general"] },
];

export const SECTIONS: readonly NavSection[] = [
  { id: "persona", label: "Джарвис", hint: "Как он выглядит, обращается и шутит." },
  { id: "voice", label: "Голос", hint: "Чем говорит и как слышит." },
  { id: "model", label: "Модель", hint: "Кто думает: облако, свой аккаунт или этот компьютер." },
  { id: "behaviour", label: "Разрешения", hint: "Что Джарвис делает сам, а о чём спрашивает." },
  { id: "skills", label: "Сценарии", hint: "Готовые задания, которые запускаются одним словом." },
  { id: "widgets", label: "Виджеты", hint: "Плитки в острове и на рабочем столе: место, размер, цвет." },
  { id: "mcp", label: "Сервисы", hint: "Программы и сайты, которыми Джарвис умеет пользоваться." },
  { id: "calendar", label: "Календарь", hint: "Планировщик и Google Календарь." },
  { id: "telegram", label: "Telegram", hint: "Свой бот: план утром, итог вечером, Джарвис с телефона." },
  { id: "mentor", label: "Наставник", hint: "Лимит на короткие видео и занятия вместо них." },
  { id: "memory", label: "Память", hint: "Что Джарвис запомнил. Любую запись можно стереть." },
  { id: "privacy", label: "Приватность", hint: "Что можно видеть и что хранить на этом компьютере." },
  { id: "general", label: "Система", hint: "Запуск, обновления и сочетания клавиш." },
];

export const sectionById = (id: Section): NavSection => SECTIONS.find((s) => s.id === id)!;
export const pageOf = (id: Section): NavPage => PAGES.find((p) => p.sections.includes(id))!;
