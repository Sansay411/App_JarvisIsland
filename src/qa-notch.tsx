// Visual QA harness for the JARVIS Dynamic Island (`qa/notch-showcase.html`).
// Renders the real `Island` component at y = 0 against a realistic desktop
// backdrop and exposes bottom state-switcher controls so every NotchNook,
// Needt, Reigne, TTS, and File-Drop state can be inspected live in Chrome.
// Sample state lives strictly in this QA harness — zero fake data in `src/island/**`.

import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/onest";
import "@fontsource-variable/jetbrains-mono";
import "./styles/tokens.css";
import "./styles/base.css";

import { Island } from "./island/Island";
import { primeShelfThumbs } from "./island/shelfThumbs";
import { normalizeSkin, SKINS, type SkinId } from "./island/skins/types";
import type { BtDevice } from "./lib/types";
import { isoDateTime } from "./planner/dates";
import { WidgetWindows } from "./qa-widget-windows";
import { type CalEvent, remember, upcoming, useAgenda } from "./store/agenda";
import { type ChatItem, useAgent } from "./store/agent";
import { useAsk } from "./store/ask";
import { useBluetooth } from "./store/bluetooth";
import { useDesk } from "./store/desk";
import { ACTIVITIES, type Activity, type Emote, emote as triggerEmote } from "./store/emote";
import { useFiles } from "./store/files";
import { EMPTY_FOCUS, localDateIso, useHub } from "./store/hub";
import { useIsland } from "./store/island";
import { useMcpPrompt } from "./store/mcpPrompt";
import { useMentor } from "./store/mentor";
import { usePrefs } from "./store/prefs";
import { useShortcuts } from "./store/shortcuts";
import { useSystem } from "./store/system";
import { useTts } from "./store/tts";
import { outputLevel, useVoice } from "./store/voice";
import { useWeather, type Weather } from "./store/weather";
import { useWidgets } from "./store/widgets";
import { LiveAnnouncer } from "./ui/LiveAnnouncer";
import { normalizeLook, type Widget } from "./widgets/model";
import { QA_PAGES } from "./widgets/PageFrame";

const SAMPLE_WEATHER: Weather = {
  place: {
    city: "Караганда",
    region: "Карагандинская область",
    country: "Казахстан",
    lat: 49.8,
    lon: 73.1,
    approximate: true,
  },
  temp: -1.3,
  feels: -5.2,
  kind: "clear",
  text: "Ясно",
  isDay: false,
  wind: 2.2,
  humidity: 81,
  hours: [
    { time: "19:00", temp: -2, kind: "clear", precip: 0 },
    { time: "21:00", temp: -3, kind: "clear", precip: 0 },
    { time: "23:00", temp: -4, kind: "partly", precip: 0 },
    { time: "01:00", temp: -5, kind: "cloud", precip: 10 },
    { time: "03:00", temp: -5, kind: "snow", precip: 40 },
    { time: "05:00", temp: -6, kind: "snow", precip: 60 },
  ],
  today: { max: 3, min: -6, kind: "clear", text: "Ясно", precip: 0, wind: 4, sunrise: "08:01", sunset: "16:40" },
  tomorrow: {
    max: 4,
    min: -5,
    kind: "cloud",
    text: "Пасмурно",
    precip: 20,
    wind: 7,
    sunrise: "08:03",
    sunset: "16:39",
  },
  tomorrowHours: [
    { time: "06:00", temp: -5, kind: "cloud", precip: 0 },
    { time: "09:00", temp: -3, kind: "cloud", precip: 10 },
    { time: "12:00", temp: 2, kind: "partly", precip: 10 },
    { time: "15:00", temp: 4, kind: "cloud", precip: 20 },
    { time: "18:00", temp: 0, kind: "cloud", precip: 10 },
    { time: "21:00", temp: -2, kind: "cloud", precip: 0 },
  ],
};

import type { ShelfItem, TaskItem } from "./lib/types";

type PresetId =
  | "compact"
  | "compact-live"
  | "nook"
  | "nook-edit"
  | "nook-more"
  | "widget-windows"
  | "focus"
  | "tray"
  | "tray-empty"
  | "ask-work"
  | "chat"
  | "thinking"
  | "weather"
  | "weather-tomorrow"
  | "empty-nook"
  | "tts"
  | "voice"
  | "drop"
  | "drop-send"
  | "files"
  | "sound"
  | "sound-single"
  | "sound-low"
  | "sound-empty"
  | "hello"
  | "shortcut-conflict"
  | "pinned"
  | "watching"
  | "nook-events"
  | "ask-actions"
  | "ask-targets"
  | "ask-talk"
  | "event-soon"
  | "event-now"
  | "compact-soon"
  | "secret"
  | `skin-${SkinId}`;

/** An agent at work, with the screen as he sees it. */
function SAMPLE_WORK(): ChatItem[] {
  const c = document.createElement("canvas");
  c.width = 960;
  c.height = 560;
  const g = c.getContext("2d")!;
  const sky = g.createLinearGradient(0, 0, 960, 560);
  sky.addColorStop(0, "#2f8df2");
  sky.addColorStop(0.6, "#8fd3ff");
  sky.addColorStop(1, "#e7f6ff");
  g.fillStyle = sky;
  g.fillRect(0, 0, 960, 560);
  g.fillStyle = "#fff";
  g.beginPath();
  g.roundRect(150, 80, 640, 420, 20);
  g.fill();
  g.fillStyle = "#eef2fb";
  g.fillRect(150, 122, 150, 378);
  for (let i = 0; i < 6; i++) {
    g.fillStyle = ["#6cc7ff", "#3b6ff0", "#ffd166", "#ff7aa8", "#8ee0b0", "#b69bff"][i]!;
    g.beginPath();
    g.roundRect(326 + (i % 3) * 150, 150 + Math.floor(i / 3) * 160, 130, 136, 14);
    g.fill();
  }
  const step = (id: string, tool: string, title: string, status: "ok" | "running", preview?: string): ChatItem => ({
    kind: "tool",
    id,
    turnId: "t",
    tool,
    title,
    status,
    args: { window: "Figma" },
    preview,
  });
  return [
    { kind: "user", id: "u", text: "Собери из этих картинок обложку в Фигме @Макет", attachments: [] },
    step("s1", "files_search", "Ищу картинки в «Загрузках»", "ok"),
    step("s2", "app_launch", "Figma", "ok"),
    step("s3", "computer_do", "Раскладываю шесть картинок по сетке", "ok", c.toDataURL("image/jpeg", 0.86)),
    step("s4", "input_type", "Подписываю обложку", "running"),
  ];
}

const SAMPLE_TOOL_FOR_ACTIVITY: Record<Activity, { tool: string; title: string }> = {
  search: { tool: "web_search", title: "Ищу в интернете" },
  read: { tool: "file_read", title: "Читаю документ" },
  type: { tool: "input_type", title: "Печатаю текст" },
  click: { tool: "input_click", title: "Нажимаю кнопку" },
  look: { tool: "screen_capture", title: "Смотрю на экран" },
  draw: { tool: "screen_point", title: "Показываю на экране" },
  files: { tool: "files_search", title: "Ищу файлы" },
  music: { tool: "media_control", title: "Переключаю трек" },
  calendar: { tool: "calendar_manage", title: "Сверяю календарь" },
  memory: { tool: "memory_save", title: "Запоминаю факт" },
  time: { tool: "reminder_create", title: "Ставлю таймер" },
  system: { tool: "system_volume", title: "Настраиваю систему" },
  code: { tool: "shell_run", title: "Выполняю команду" },
  connect: { tool: "mcp__github__list_issues", title: "Запрос к MCP" },
  speak: { tool: "speak_aloud", title: "Озвучиваю ответ" },
  work: { tool: "custom_unknown_tool", title: "Выполняю задачу" },
};

function makeCoverArtDataUrl(hue: "ocean" | "crimson" | "gold"): string {
  const c = document.createElement("canvas");
  c.width = 128;
  c.height = 128;
  const ctx = c.getContext("2d");
  if (!ctx) return "";
  const g = ctx.createRadialGradient(64, 42, 8, 64, 70, 78);
  if (hue === "ocean") {
    g.addColorStop(0, "#3b9eff");
    g.addColorStop(0.55, "#0d4a8a");
    g.addColorStop(1, "#061326");
  } else if (hue === "crimson") {
    g.addColorStop(0, "#ff5e7a");
    g.addColorStop(0.55, "#9c1f3d");
    g.addColorStop(1, "#1a070d");
  } else {
    g.addColorStop(0, "#ffd257");
    g.addColorStop(0.55, "#b86b11");
    g.addColorStop(1, "#1c1004");
  }
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, 128, 128);

  // Subtle horizon silhouette echoing Ref 2 cover art.
  ctx.fillStyle = "rgba(4, 6, 10, 0.78)";
  ctx.beginPath();
  ctx.arc(58, 74, 15, 0, Math.PI * 2);
  ctx.fill();
  ctx.beginPath();
  ctx.ellipse(58, 122, 30, 34, 0, Math.PI, 0);
  ctx.fill();
  return c.toDataURL("image/png");
}

/** Calendar blocks around «now» so the overview shows past, now and next. */
function buildSampleEvents(variant: "day" | "soon" | "now"): CalEvent[] {
  const base = new Date();
  base.setSeconds(0, 0);
  const at = (min: number) => isoDateTime(new Date(base.getTime() + min * 60_000));
  const today = localDateIso(base);
  const tomorrow = localDateIso(new Date(base.getTime() + 86_400_000));
  let n = 1;
  const ev = (
    start: string,
    end: string,
    title: string,
    category: string,
    extra: Partial<CalEvent> = {},
  ): CalEvent => ({
    id: `qa-ev-${n++}`,
    title,
    notes: "",
    location: "",
    start,
    end,
    allDay: start.length === 10,
    color: "",
    category,
    done: false,
    seriesId: null,
    googleId: null,
    recurring: false,
    updatedAt: base.toISOString(),
    ...extra,
  });
  if (variant === "soon") return [ev(at(6), at(66), "Встреча с заказчиком", "work", { location: "Zoom" })];
  if (variant === "now") return [ev(at(-1), at(89), "Глубокая работа: jarvis-island", "project")];
  return [
    ev(today, tomorrow, "Неделя без коротких видео", "study"),
    ev(at(-190), at(-170), "Стендап", "work", { done: true }),
    ev(at(-35), at(25), "Глубокая работа: jarvis-island", "project"),
    ev(at(40), at(85), "Созвон по архитектуре TTS", "work", { location: "Zoom" }),
    ev(at(180), at(240), "Зал: ноги", "sport"),
  ];
}

function buildSampleTasks(): TaskItem[] {
  const today = localDateIso();
  const nowIso = new Date().toISOString();
  return [
    {
      id: "qa-t1",
      title: "Подготовить еженедельный отчёт",
      notes: "",
      scheduledDate: today,
      scheduledTime: "15:00",
      color: "blue",
      completed: false,
      completedAt: null,
      createdAt: nowIso,
    },
    {
      id: "qa-t2",
      title: "Созвон по архитектуре TTS",
      notes: "",
      scheduledDate: today,
      scheduledTime: "16:30",
      color: "amber",
      completed: false,
      completedAt: null,
      createdAt: nowIso,
    },
    {
      id: "qa-t3",
      title: "Тренировка в зале",
      notes: "",
      scheduledDate: today,
      scheduledTime: "18:15",
      color: "coral",
      completed: false,
      completedAt: null,
      createdAt: nowIso,
    },
    {
      id: "qa-t4",
      title: "Ревью ветки feat/agent-control",
      notes: "",
      scheduledDate: today,
      scheduledTime: "20:00",
      color: "emerald",
      completed: false,
      completedAt: null,
      createdAt: nowIso,
    },
  ];
}

/** QA-only preview pictures for shelf tiles (canvas gradients). */
function qaThumb(a: string, b: string, label: string): string {
  const c = document.createElement("canvas");
  c.width = 192;
  c.height = 192;
  const g = c.getContext("2d")!;
  const grad = g.createLinearGradient(0, 0, 192, 192);
  grad.addColorStop(0, a);
  grad.addColorStop(1, b);
  g.fillStyle = grad;
  g.fillRect(0, 0, 192, 192);
  g.fillStyle = "rgba(255,255,255,0.85)";
  g.font = "600 22px sans-serif";
  g.fillText(label, 18, 44);
  return c.toDataURL("image/png");
}

/** Everyday folders and fresh pictures for «Полка». */
function seedDesk() {
  const at = (h: number, m: number, back = 0) => {
    const d = new Date();
    d.setDate(d.getDate() - back);
    d.setHours(h, m, 0, 0);
    return d.getTime();
  };
  const tones = [
    ["#6cc7ff", "#1f62d6"],
    ["#ffd9a0", "#d97a3a"],
    ["#c9b8ff", "#5a49c9"],
    ["#a6e3c0", "#2c7f63"],
    ["#ffb3c8", "#b83a68"],
    ["#dfe6f3", "#7d8ba8"],
  ];
  const paths = Array.from({ length: 14 }, (_, i) => `C:\\qa\\pic-${i}.png`);
  primeShelfThumbs(
    Object.fromEntries(paths.map((p, i) => [p, qaThumb(tones[i % 6]![0]!, tones[(i * 5 + 1) % 6]![1]!, "")])),
  );
  useDesk.setState({
    folders: [
      { id: "screenshots", path: "C:\\qa\\s", count: 25, more: false, changed: at(14, 19), covers: paths.slice(0, 3) },
      { id: "downloads", path: "C:\\qa\\d", count: 500, more: false, changed: at(12, 9), covers: paths.slice(3, 6) },
      { id: "desktop", path: "C:\\qa\\t", count: 31, more: false, changed: at(18, 2, 1), covers: paths.slice(6, 8) },
      { id: "documents", path: "C:\\qa\\m", count: 148, more: false, changed: at(10, 0, 6), covers: [] },
    ],
    recent: paths.map((path, i) => ({ path, name: `pic-${i}.png`, changed: at(12, i) })),
  });
}

function buildSampleShelf(): ShelfItem[] {
  const nowIso = new Date().toISOString();
  primeShelfThumbs({
    "C:\\Users\\-pin\\Pictures\\Rocks.png": qaThumb("#6aa7d8", "#2c4a63", "Tahoe"),
    "C:\\Users\\-pin\\Videos\\demo-island.mp4": qaThumb("#3b2a1c", "#0e0e10", "▶ 0:22"),
  });
  return [
    {
      id: "qa-s0",
      kind: "file",
      label: "Rocks.png",
      value: "C:\\Users\\-pin\\Pictures\\Rocks.png",
      subtitle: "Pictures\\Rocks.png",
      sizeBytes: 1_204_000,
      exists: true,
      pinned: false,
      createdAt: nowIso,
    },
    {
      id: "qa-s4",
      kind: "file",
      label: "demo-island.mp4",
      value: "C:\\Users\\-pin\\Videos\\demo-island.mp4",
      subtitle: "Videos\\demo-island.mp4",
      sizeBytes: 9_400_000,
      exists: true,
      pinned: false,
      createdAt: nowIso,
    },
    {
      id: "qa-s5",
      kind: "file",
      label: "Отчёт_за_ноябрь_финальный.pdf",
      value: "C:\\Users\\-pin\\Desktop\\Отчёт_за_ноябрь_финальный.pdf",
      subtitle: "Desktop",
      sizeBytes: 320_000,
      exists: false,
      pinned: false,
      createdAt: nowIso,
    },
    {
      id: "qa-s1",
      kind: "file",
      label: "JARVIS-Architecture-2026.pdf",
      value: "C:\\Users\\-pin\\Documents\\Jarvis\\docs\\JARVIS-Architecture-2026.pdf",
      subtitle: "docs\\JARVIS-Architecture-2026.pdf",
      sizeBytes: 2_485_120,
      exists: true,
      pinned: true,
      createdAt: nowIso,
    },
    {
      id: "qa-s2",
      kind: "text",
      label: "Проверить задержку первого аудио-чанка Edge Neural (< 220 мс)",
      value: "Проверить задержку первого аудио-чанка Edge Neural (< 220 мс) и кэш SHA-256.",
      subtitle: "76 симв.",
      sizeBytes: null,
      exists: true,
      pinned: false,
      createdAt: nowIso,
    },
    {
      id: "qa-s3",
      kind: "url",
      label: "tauri.app/v2/reference/javascript/api",
      value: "https://tauri.app/v2/reference/javascript/api",
      subtitle: "Веб-ссылка",
      sizeBytes: null,
      exists: true,
      pinned: false,
      createdAt: nowIso,
    },
  ];
}

/** What a page of JARVIS looks like inside: his styles and his own script. */
const SAMPLE_PAGE = `<!doctype html><style>
  html{color-scheme:dark;--text:#fff;--dim:#9c9ca5;--accent:#4db5ff}
  body{margin:0;height:100vh;display:grid;grid-template-columns:1fr auto;align-items:center;gap:12px;padding:0 16px;box-sizing:border-box;font:560 12.5px Onest,system-ui;color:var(--text)}
  b{display:block;font-size:30px;letter-spacing:-.04em;line-height:1.05}span{color:var(--dim)}
  button{width:44px;height:44px;border:0;border-radius:50%;background:var(--accent);color:#00233d;font:600 24px/1 Onest,system-ui}
</style><div><b id=n>4</b><span>стакана из 8</span></div><button aria-label="Ещё стакан" onclick="n.textContent=+n.textContent+1">+</button>`;

const tile = (w: Partial<Widget> & Pick<Widget, "id" | "kind" | "title" | "size">): Widget => ({
  place: "island",
  shown: true,
  color: "graphite",
  onTop: false,
  locked: false,
  config: null,
  hosts: [],
  net: false,
  rev: 0,
  src: "",
  ...w,
});
const SAMPLE_WIDGETS: Widget[] = [
  tile({ id: "qa-player", kind: "player", title: "Плеер", size: "l" }),
  tile({ id: "qa-weather", kind: "weather", title: "Погода", size: "m" }),
  tile({
    id: "qa-count",
    kind: "countdown",
    title: "Отпуск",
    size: "s",
    color: "coral",
    config: { date: `${new Date().getFullYear() + 1}-01-20`, label: "до отпуска" },
  }),
  tile({
    id: "qa-note",
    kind: "note",
    title: "Заметка",
    size: "s",
    color: "sun",
    config: { text: "Забрать посылку\nдо семи" },
  }),
  tile({ id: "qa-water", kind: "html", title: "Вода", size: "m" }),
  tile({ id: "qa-focus", kind: "focus", title: "Фокус", size: "m", color: "violet" }),
];

const PRESETS: Array<{ id: PresetId; label: string }> = [
  { id: "compact", label: "1. Compact (Покой)" },
  { id: "compact-live", label: "2. Compact + Медиа + Фокус" },
  { id: "nook", label: "3. Обзор: Плеер + Календарь (NotchNook)" },
  { id: "nook-edit", label: "3c. Обзор: расстановка виджетов" },
  { id: "nook-more", label: "3d. Обзор: другие виджеты" },
  { id: "widget-windows", label: "3e. Виджеты окнами (&size=s|m|l)" },
  { id: "focus", label: "4. Обзор: идёт фокус" },
  { id: "tray", label: "6. Deck: Полка (Tray)" },
  { id: "tray-empty", label: "6b. Полка пустая" },
  { id: "ask-work", label: "Чат: агент за работой" },
  { id: "chat", label: "Окно чата: агент за работой" },
  { id: "thinking", label: "2b. Думает (компакт)" },
  { id: "weather", label: "12. Погода (карточка)" },
  { id: "weather-tomorrow", label: "12б. Погода на завтра" },
  { id: "empty-nook", label: "3b. Обзор: без музыки и задач" },
  { id: "tts", label: "8. Озвучка TTS (Живые глаза)" },
  { id: "voice", label: "9. Голосовой диалог" },
  { id: "drop", label: "10. Сброс файлов (Drop)" },
  { id: "drop-send", label: "10b. Сброс над «В Telegram»" },
  { id: "files", label: "11. Действия с файлом (+ На полку)" },
  { id: "sound", label: "13. Звук: AirPods (каждый наушник и кейс)" },
  { id: "sound-single", label: "13b. Звук: накладные наушники" },
  { id: "sound-low", label: "13c. Звук: садятся" },
  { id: "sound-empty", label: "13d. Звук: ничего не подключено" },
  { id: "hello", label: "14. Наушники подключились" },
  { id: "shortcut-conflict", label: "14b. Конфликт клавиш" },
  { id: "pinned", label: "15. Закреплённый остров" },
  { id: "watching", label: "17. Компакт: минуты TikTok" },
  { id: "nook-events", label: "18. Обзор: события календаря" },
  { id: "ask-actions", label: "Чат: действия через /" },
  { id: "ask-targets", label: "Чат: цели через @" },
  { id: "ask-talk", label: "Чат: разговор" },
  { id: "event-soon", label: "19. Событие через 6 мин" },
  { id: "event-now", label: "19b. Событие начинается" },
  { id: "compact-soon", label: "19c. Компакт: событие скоро" },
  { id: "secret", label: "24. Подключение: ввод ключа" },
  ...SKINS.map((s) => ({ id: `skin-${s.id}` as const, label: `Облик: ${s.label}` })),
];

const SOURCES: Array<{
  id: string;
  label: string;
  app: string;
  track: string;
  artist: string;
  hue: "ocean" | "crimson" | "gold";
}> = [
  { id: "spotify", label: "Spotify", app: "Spotify.exe", track: "Stargazing", artist: "Myles Smith", hue: "ocean" },
  {
    id: "apple",
    label: "Apple Music",
    app: "AppleMusic.exe",
    track: "Cocoon",
    artist: "Björk · Vespertine",
    hue: "crimson",
  },
  {
    id: "yandex",
    label: "Яндекс Музыка",
    app: "YandexMusic.exe",
    track: "Ночной полёт",
    artist: "Антон Беляев",
    hue: "gold",
  },
];

/** Battery samples every 10 minutes falling linearly from `from` to `to`. */
function qaHistory(from: number, to: number, hours: number): Array<[number, number]> {
  const now = Date.now();
  const steps = Math.max(2, Math.round((hours * 60) / 10));
  return Array.from(
    { length: steps + 1 },
    (_, i) =>
      [now - (hours * 3600_000 * (steps - i)) / steps, Math.round(from + ((to - from) * i) / steps)] as [
        number,
        number,
      ],
  );
}

function buildBtDevices(variant: "pods" | "single" | "low" | "away"): BtDevice[] {
  const now = Date.now();
  const base: Omit<BtDevice, "id" | "name" | "kind" | "connected" | "battery"> = {
    lidOpen: null,
    model: null,
    vendor: null,
    audioOutput: false,
    history: [],
    minutesLeft: null,
    drainPerHour: null,
    updatedAt: now - 20_000,
    left: null,
    right: null,
    case: null,
  };
  const pods: BtDevice = {
    ...base,
    id: "qa-pods",
    name: "AirPods Pro Артёма",
    kind: "earbuds",
    connected: true,
    battery: 80,
    left: { level: 90, charging: false, inEar: true },
    right: { level: 80, charging: false, inEar: true },
    case: { level: 40, charging: true, inEar: null },
    model: "AirPods Pro 2 (USB‑C)",
    vendor: "Apple",
    audioOutput: true,
    history: qaHistory(100, 80, 2.2),
    minutesLeft: 250,
    drainPerHour: 19,
  };
  const sony: BtDevice = {
    ...base,
    id: "qa-sony",
    name: "WH-1000XM5",
    kind: "headphones",
    connected: true,
    battery: variant === "low" ? 12 : 64,
    vendor: "Sony",
    audioOutput: true,
    history: variant === "low" ? qaHistory(46, 12, 5) : qaHistory(92, 64, 5),
    minutesLeft: variant === "low" ? 105 : 11 * 60 + 30,
    drainPerHour: variant === "low" ? 6.8 : 5.6,
  };
  const keyboard: BtDevice = {
    ...base,
    id: "qa-kb",
    name: "Keyboard K380",
    kind: "keyboard",
    connected: true,
    battery: 70,
    vendor: "Logitech",
  };
  const mouse: BtDevice = {
    ...base,
    id: "qa-mouse",
    name: "MX Master 3S",
    kind: "mouse",
    connected: true,
    battery: 15,
    vendor: "Logitech",
  };
  const phone: BtDevice = {
    ...base,
    id: "qa-phone",
    name: "iPhone",
    kind: "phone",
    connected: false,
    battery: 60,
    vendor: "Apple",
  };
  switch (variant) {
    case "pods":
      return [pods, keyboard, mouse, phone];
    case "single":
    case "low":
      return [sony, keyboard, phone];
    case "away":
      return [
        {
          ...pods,
          connected: false,
          audioOutput: false,
          battery: 60,
          left: null,
          right: null,
          case: null,
          history: [],
        },
        keyboard,
        phone,
      ];
  }
}

function QaHarness() {
  const [activePreset, setActivePreset] = useState<PresetId>("nook");
  const [sourceIdx, setSourceIdx] = useState<number>(0);
  const [activeSkin, setActiveSkin] = useState<SkinId>("octopus");
  const [activeActivity, setActiveActivity] = useState<Activity | null>(null);

  const selectSkin = (skin: SkinId) => {
    setActiveSkin(skin);
    usePrefs.getState().setSkin(skin);
  };

  const selectActivity = (act: Activity | null) => {
    setActiveActivity(act);
    if (!act) {
      useAgent.setState({
        activeTurn: null,
        phase: null,
        items: [],
        runningTool: null,
        awaitingCount: 0,
        awaitingToolTitle: null,
      });
      return;
    }
    const sample = SAMPLE_TOOL_FOR_ACTIVITY[act];
    useAgent.setState({
      activeTurn: "qa-turn",
      phase: "acting",
      runningTool: { tool: sample.tool, title: sample.title },
      awaitingCount: 0,
      awaitingToolTitle: null,
      items: [
        {
          kind: "tool",
          id: `qa-tool-${act}`,
          turnId: "qa-turn",
          tool: sample.tool,
          title: sample.title,
          status: "running",
          args: {},
        },
      ],
    });
  };

  const seedMedia = (idx: number, playing = true) => {
    const src = SOURCES[idx % SOURCES.length]!;
    const key = `qa-track-${src.id}`;
    useSystem.setState({
      audio: { volume: 68, muted: false, device: "Динамики (Realtek Audio)" },
      brightness: [{ id: "internal", name: "Встроенный дисплей", kind: "internal", brightness: 82, supported: true }],
      media: {
        available: true,
        sourceApp: src.app,
        title: src.track,
        artist: src.artist,
        album: src.track,
        status: playing ? "playing" : "paused",
        positionMs: 102_000,
        durationMs: 174_000,
        positionSampledAt: Date.now(),
        canToggle: true,
        canNext: true,
        canPrevious: true,
        trackKey: key,
      },
      artwork: {
        trackKey: key,
        dataUrl: makeCoverArtDataUrl(src.hue),
      },
    });
  };

  const applyPreset = (id: PresetId, srcIndex = sourceIdx) => {
    setActivePreset(id);

    // Reset transient modal flags first.
    void useTts.getState().stop();
    outputLevel.set(0);
    useVoice.setState({ state: "idle", error: null, userLine: "", assistantLine: "" });
    useFiles.setState({ open: false, loading: false, error: null, paths: [], files: [], actions: [], job: null });
    useMcpPrompt.setState({ prompt: null, submitting: false, error: null });
    useBluetooth.setState({
      devices: buildBtDevices(
        id === "sound-single" ? "single" : id === "sound-low" ? "low" : id === "sound-empty" ? "away" : "pods",
      ),
      hello: null,
    });
    useShortcuts.setState({ problems: [], card: false, dismissedKey: null });
    useIsland.setState({ pinned: id === "pinned" });
    if (id !== "watching") useMentor.setState({ watching: null });
    useAgenda.setState({
      events: id === "nook-events" ? buildSampleEvents("day") : [],
      card: null,
      soon: null,
    });

    // Seed baseline Hub data for realistic inspection.
    seedDesk();
    useHub.setState({
      tasks: buildSampleTasks(),
      shelf: id === "tray-empty" ? [] : buildSampleShelf(),
      missionSteps: [],
    });

    const activeFocus = {
      active: true,
      paused: false,
      taskId: "qa-t1",
      title: "Глубокая работа над главным проектом",
      totalSec: 25 * 60,
      remainingSec: 17 * 60 + 55,
      startedAt: new Date(Date.now() - 7 * 60 * 1000).toISOString(),
      endsAt: new Date(Date.now() + (17 * 60 + 55) * 1000).toISOString(),
      completedToday: 3,
      minutesToday: 75,
    };

    useAgent.setState(
      id === "thinking"
        ? {
            activeTurn: "qa-turn",
            phase: "acting",
            runningTool: { tool: "web_search", title: "Ищу погоду на завтра" },
            awaitingCount: 0,
            awaitingToolTitle: null,
            items: [
              {
                kind: "tool",
                id: "qa-tool",
                turnId: "qa-turn",
                tool: "web_search",
                title: "Ищу погоду на завтра",
                status: "running",
                args: {},
              },
            ],
          }
        : { activeTurn: null, phase: null, runningTool: null, awaitingCount: 0, awaitingToolTitle: null, items: [] },
    );
    setActiveActivity(id === "thinking" ? "search" : null);
    useWeather.setState({
      card:
        id === "weather" ? SAMPLE_WEATHER : id === "weather-tomorrow" ? { ...SAMPLE_WEATHER, focus: "tomorrow" } : null,
      here: SAMPLE_WEATHER,
      loadedAt: Date.now(),
    });

    switch (id.startsWith("skin-") ? "compact" : id) {
      case "weather":
      case "weather-tomorrow":
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "thinking":
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "empty-nook":
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS, tasks: [] });
        useIsland.setState({
          hovered: true,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "nook-events":
        seedMedia(srcIndex, true);
        useHub.setState({ focus: EMPTY_FOCUS, tasks: buildSampleTasks().slice(0, 2) });
        useIsland.setState({
          hovered: true,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "ask-actions":
      case "ask-targets":
      case "ask-talk": {
        seedMedia(srcIndex, true);
        const talk = id === "ask-talk";
        useAgent.setState({
          items: [
            { kind: "user", id: "a1", text: "какой монитор лучше для макетов?", attachments: [] },
            {
              kind: "assistant",
              id: "a2",
              turnId: "t",
              streaming: false,
              text: "Второй: он светлее и шире. Первый оставь переписке, она и так занимает больше места, чем заслуживает.",
            },
          ],
        });
        useAsk.setState({ from: talk ? 0 : null, text: talk ? "" : id === "ask-actions" ? "/" : "перенеси @" });
        useIsland.setState({
          hovered: true,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        if (!talk) {
          window.setTimeout(() => {
            const line = document.querySelector<HTMLInputElement>(".ask-input");
            line?.focus();
            line?.setSelectionRange(line.value.length, line.value.length);
          }, 700);
        }
        break;
      }

      case "ask-work":
      case "chat":
        seedMedia(srcIndex, true);
        useAgent.setState({ items: SAMPLE_WORK(), activeTurn: "t", phase: "acting", runningTool: null });
        useAsk.setState({ from: id === "ask-work" ? 0 : null, text: "" });
        useIsland.setState({
          hovered: true,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: id === "chat",
          clipsOpen: false,
        });
        break;

      case "event-soon":
      case "event-now":
      case "compact-soon": {
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        const events = buildSampleEvents(id === "event-now" ? "now" : "soon");
        const u = upcoming(events, new Date(), 10);
        if (u) remember(u);
        useAgenda.setState({ events, card: id === "compact-soon" ? null : u, soon: u && !u.started ? u : null });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;
      }

      case "watching":
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        useMentor.setState({
          watching: { site: "tiktok", label: "TikTok", usedSec: 452, limitSec: 600, strict: null },
        });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "compact":
        if (id.startsWith("skin-")) {
          selectSkin(normalizeSkin(id.slice("skin-".length)));
        }
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "compact-live":
        seedMedia(srcIndex, true);
        useHub.setState({ focus: activeFocus });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "nook":
      case "nook-edit":
      case "nook-more":
      case "widget-windows":
        seedMedia(srcIndex, true);
        if (id === "nook-more") {
          QA_PAGES["qa-water"] = SAMPLE_PAGE;
          useWidgets.setState({ list: SAMPLE_WIDGETS });
        }
        usePrefs.setState({ board: normalizeLook(new URLSearchParams(location.search).get("look")) });
        if (id === "nook-edit") window.setTimeout(() => useWidgets.getState().setEditing(true), 900);
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: true,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "focus":
        seedMedia(srcIndex, true);
        useHub.setState({ focus: activeFocus });
        useIsland.setState({
          hovered: true,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "tray":
      case "tray-empty":
        seedMedia(srcIndex, true);
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: true,
          peekDeck: "tray",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "tts":
        seedMedia(srcIndex, false);
        useHub.setState({
          focus: EMPTY_FOCUS,
          missionSteps: [
            { id: "s1", title: "Собрать телеметрию окон и процессов", status: "done" },
            { id: "s2", title: "Озвучить утренний брифинг вслух", status: "running" },
            { id: "s3", title: "Запустить сессию глубокого фокуса", status: "pending" },
          ],
        });
        useIsland.setState({
          hovered: true,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        void useTts
          .getState()
          .speak("Доброе утро, Данила. На сегодня запланировано четыре задачи, всё готово к глубокому фокусу.");
        break;

      case "voice":
        useVoice.setState({
          state: "speaking",
          error: null,
          userLine: "Джарвис, включи режим фокуса на двадцать пять минут",
          assistantLine: "Запускаю глубокий фокус на двадцать пять минут и приглушаю лишние окна.",
        });
        outputLevel.set(0.62);
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: true,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "drop":
      case "drop-send":
        useIsland.setState({
          hovered: true,
          dragOver: true,
          dropOnSend: id === "drop-send",
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "sound":
      case "sound-single":
      case "sound-low":
      case "sound-empty":
        seedMedia(srcIndex, true);
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: true,
          peekDeck: "sound",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "hello":
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        useBluetooth.setState({ hello: { id: "qa-pods", reason: "connected", at: Date.now() } });
        break;

      case "pinned":
        seedMedia(srcIndex, true);
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: false,
          peekDeck: "nook",
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "secret":
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        // `&kind=password|code`: a sign-in field instead of a service key.
        if (["password", "code"].includes(new URLSearchParams(location.search).get("kind") ?? "")) {
          const code = new URLSearchParams(location.search).get("kind") === "code";
          useMcpPrompt.setState({
            prompt: {
              promptId: "qa-secret-2",
              kind: code ? "code" : "password",
              serviceId: "github.com",
              serviceName: "github.com",
              description: "",
              note: null,
              fields: [{ key: "secret", label: code ? "Код из сообщения" : "Пароль", hint: null, link: null }],
            },
          });
          break;
        }
        useMcpPrompt.setState({
          prompt: {
            promptId: "qa-secret-1",
            serviceId: "notion",
            serviceName: "Notion",
            description: "Страницы и базы Notion: найти, прочитать, создать заметку или строку в базе.",
            note: null,
            fields: [
              {
                key: "NOTION_TOKEN",
                label: "Токен интеграции",
                hint: "Создайте внутреннюю интеграцию и откройте ей доступ к нужным страницам.",
                link: "https://www.notion.so/profile/integrations",
                placeholder: "ntn_…",
                optional: false,
              },
            ],
          },
          submitting: false,
          error: null,
        });
        break;

      case "shortcut-conflict":
        useSystem.setState({ media: null, artwork: null });
        useHub.setState({ focus: EMPTY_FOCUS });
        useShortcuts.setState({
          problems: [
            {
              action: "clipboard",
              label: "История буфера",
              shortcut: "Ctrl+Alt+V",
              reason: "«Ctrl+Alt+V» уже занято другой программой",
            },
          ],
          card: true,
          dismissedKey: null,
        });
        useIsland.setState({
          hovered: false,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;

      case "files":
        useFiles.setState({
          open: true,
          loading: false,
          error: null,
          paths: ["C:\\Users\\-pin\\Documents\\Spec-2026.pdf"],
          files: [
            {
              path: "C:\\Users\\-pin\\Documents\\Spec-2026.pdf",
              name: "Spec-2026.pdf",
              ext: "pdf",
              kind: "pdf",
              size: 1_842_300,
              width: null,
              height: null,
              durationS: null,
              pages: 18,
              videoCodec: null,
              audioCodec: null,
              thumbnail: null,
            },
          ],
          actions: [
            { id: "ask:summarize", label: "Кратко пересказать", hint: null, primary: true },
            { id: "chat", label: "В чат", hint: null, primary: true },
            { id: "open", label: "Открыть", hint: null, primary: false },
            { id: "reveal", label: "Показать в папке", hint: null, primary: false },
          ],
          job: null,
          height: 210,
        });
        useIsland.setState({
          hovered: true,
          dragOver: false,
          voiceOpen: false,
          workspaceOpen: false,
          clipsOpen: false,
        });
        break;
    }
  };

  useEffect(() => {
    document.body.classList.add("island-window");
    const params = new URLSearchParams(window.location.search);
    const srcParam = params.get("source");
    const foundSrc = srcParam ? SOURCES.findIndex((s) => s.id === srcParam) : -1;
    const initialSrc = foundSrc >= 0 ? foundSrc : 0;
    if (foundSrc >= 0) setSourceIdx(foundSrc);

    const presetParam = params.get("preset") as PresetId | null;
    const valid = PRESETS.some((p) => p.id === presetParam) ? presetParam! : "nook";
    applyPreset(valid, initialSrc);

    const skinParam = params.get("skin");
    if (skinParam) selectSkin(normalizeSkin(skinParam));

    const actParam = params.get("activity") as Activity | null;
    if (actParam && ACTIVITIES.some((a) => a.id === actParam)) {
      if (!presetParam) applyPreset("compact", initialSrc);
      selectActivity(actParam);
    }

    const emoteParam = params.get("emote") as Emote | null;
    if (emoteParam) window.setTimeout(() => triggerEmote(emoteParam), 120);
  }, []);

  const cycleSource = (idx: number) => {
    setSourceIdx(idx);
    seedMedia(idx, true);
  };

  const params = new URLSearchParams(window.location.search);
  return (
    <div style={styles.wallpaper}>
      {/* Simulated physical monitor top bezel line at y = 0 */}
      <div style={styles.bezelHairline} aria-hidden="true" />

      {/* Real Dynamic Island component */}
      {params.get("preset") === "widget-windows" ? <WidgetWindows page={SAMPLE_PAGE} /> : <Island />}

      {/* Visual QA State Switcher Dock at bottom */}
      <div style={params.get("dock") === "0" ? { display: "none" } : styles.dockWrap}>
        <div style={styles.dockHeader}>
          <span style={styles.dockTitle}>JARVIS Dynamic Island · Visual QA</span>
          <div style={styles.sourceGroup}>
            <span style={styles.sourceHint}>Источник медиа:</span>
            {SOURCES.map((s, idx) => (
              <button
                key={s.id}
                type="button"
                onClick={() => cycleSource(idx)}
                style={{
                  ...styles.sourceChip,
                  ...(sourceIdx === idx ? styles.sourceChipActive : null),
                }}
              >
                {s.label}
              </button>
            ))}
            <button
              type="button"
              onClick={() => useSystem.setState({ media: null, artwork: null })}
              style={styles.sourceChip}
            >
              Без музыки
            </button>
          </div>
        </div>

        <div style={styles.skinRow}>
          <span style={styles.sourceHint}>Облик:</span>
          {SKINS.map((s) => (
            <button
              key={s.id}
              type="button"
              data-skin-pick={s.id}
              onClick={() => selectSkin(s.id)}
              style={{
                ...styles.sourceChip,
                ...(activeSkin === s.id ? styles.sourceChipActive : null),
              }}
            >
              {s.label}
            </button>
          ))}
        </div>

        <div style={styles.skinRow}>
          <span style={styles.sourceHint}>Работа:</span>
          <button
            type="button"
            onClick={() => selectActivity(null)}
            style={{
              ...styles.sourceChip,
              ...(activeActivity === null ? styles.sourceChipActive : null),
            }}
          >
            Нет
          </button>
          {ACTIVITIES.map((a) => (
            <button
              key={a.id}
              type="button"
              data-activity-pick={a.id}
              onClick={() => selectActivity(a.id)}
              style={{
                ...styles.sourceChip,
                ...(activeActivity === a.id ? styles.sourceChipActive : null),
              }}
            >
              {a.label}
            </button>
          ))}
        </div>

        <div style={styles.presetGrid}>
          {PRESETS.map((p) => {
            const active = activePreset === p.id;
            return (
              <button
                key={p.id}
                type="button"
                data-preset={p.id}
                onClick={() => applyPreset(p.id)}
                style={{
                  ...styles.presetBtn,
                  ...(active ? styles.presetBtnActive : null),
                }}
              >
                {p.label}
              </button>
            );
          })}
        </div>
      </div>
    </div>
  );
}

const styles: Record<string, React.CSSProperties> = {
  wallpaper: {
    position: "fixed",
    inset: 0,
    background: "radial-gradient(120% 80% at 50% 0%, #243242 0%, #161f2b 48%, #0d1219 100%)",
    overflow: "hidden",
  },
  bezelHairline: {
    position: "fixed",
    top: 0,
    left: 0,
    right: 0,
    height: 1,
    background: "#000",
    pointerEvents: "none",
  },
  dockWrap: {
    position: "fixed",
    left: "50%",
    bottom: 18,
    transform: "translateX(-50%)",
    width: "min(94vw, 960px)",
    padding: "12px 14px",
    borderRadius: 16,
    background: "rgba(10, 11, 15, 0.9)",
    boxShadow: "0 16px 40px rgba(0,0,0,0.5), inset 0 0 0 1px rgba(255,255,255,0.08)",
    display: "flex",
    flexDirection: "column",
    gap: 10,
    zIndex: 50,
  },
  dockHeader: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    flexWrap: "wrap",
    gap: 8,
  },
  dockTitle: {
    fontSize: 12,
    fontWeight: 650,
    color: "#f2f2f0",
    letterSpacing: "0.01em",
  },
  sourceGroup: {
    display: "flex",
    alignItems: "center",
    flexWrap: "wrap",
    gap: 5,
  },
  skinRow: {
    display: "flex",
    alignItems: "center",
    flexWrap: "wrap",
    gap: 5,
  },
  sourceHint: {
    fontSize: 11,
    color: "#7c7c86",
    marginRight: 2,
  },
  sourceChip: {
    height: 23,
    padding: "0 9px",
    borderRadius: 999,
    background: "#181920",
    boxShadow: "inset 0 0 0 1px rgba(255,255,255,0.08)",
    color: "#a4a4aa",
    fontSize: 11,
    fontWeight: 560,
  },
  sourceChipActive: {
    background: "#262834",
    color: "#ffffff",
    boxShadow: "inset 0 0 0 1px rgba(255,255,255,0.22)",
  },
  presetGrid: {
    display: "flex",
    flexWrap: "wrap",
    gap: 6,
  },
  presetBtn: {
    height: 28,
    padding: "0 11px",
    borderRadius: 9,
    background: "#15161c",
    boxShadow: "inset 0 0 0 1px rgba(255,255,255,0.07)",
    color: "#b4b4bc",
    fontSize: 11.5,
    fontWeight: 560,
  },
  presetBtnActive: {
    background: "#0066cc",
    color: "#ffffff",
    boxShadow: "0 2px 10px rgba(0, 102, 204, 0.35)",
  },
};

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <LiveAnnouncer />
    <QaHarness />
  </StrictMode>,
);
