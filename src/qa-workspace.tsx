// Visual & Interactive QA Harness for WorkspaceView & SettingsApp.
// Served at `/qa/workspace-showcase.html` for live browser verification.

import { useMotionValue } from "motion/react";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/onest";
import "@fontsource-variable/jetbrains-mono";
import "./styles/tokens.css";
import "./styles/base.css";
import "./island/island.css";
import { Eyes } from "./island/Eyes";
import { BROW_H, bottomRadius, notchPath } from "./island/geometry";
import { ensureWorkspaceFeeds, useWorkspaceTts, workspaceTtsLevel } from "./lib/workspace-ipc";
import type { ModelSectionQaMock } from "./settings/ModelSection";
import SettingsApp, { type SpeechModel, type TaskRecord } from "./settings/SettingsApp";
import type { DiagnosticsSnapshot } from "./settings/support";
import { type ChatItem, type PlanStep, useAgent } from "./store/agent";
import { useIsland } from "./store/island";
import { usePrefs } from "./store/prefs";
import { LiveAnnouncer } from "./ui/LiveAnnouncer";
import { WorkspaceView } from "./workspace/WorkspaceView";

type QaScene =
  | "workspace-active"
  | "workspace-resilience"
  | "workspace-empty"
  | "workspace-quota"
  | "settings-general"
  | "settings-voice"
  | "settings-behaviour"
  | "settings-skills"
  | "settings-widgets"
  | "settings-mcp"
  | "settings-model"
  | "settings-mode"
  | "settings-accounts"
  | "settings-persona"
  | "settings-memory";

const QA_DIAGNOSTICS: DiagnosticsSnapshot = {
  uptimeSecs: 5412,
  trackerHz: 59.9,
  workingSetMb: 124.6,
  monitors: [
    {
      id: 1,
      name: "\\\\.\\DISPLAY1",
      primary: true,
      bounds: { x: 0, y: 0, width: 2560, height: 1440 },
      workArea: { x: 0, y: 0, width: 2560, height: 1400 },
      scale: 1.25,
    },
    {
      id: 2,
      name: "\\\\.\\DISPLAY2",
      primary: false,
      bounds: { x: 2560, y: 0, width: 1920, height: 1080 },
      workArea: { x: 2560, y: 0, width: 1920, height: 1040 },
      scale: 1.0,
    },
  ],
};

const QA_TASKS: TaskRecord[] = [
  {
    id: "qa-t1",
    request: "Разложи VS Code и браузер рядом",
    status: "completed",
    steps: 2,
    error: null,
    startedAt: "2026-12-24T09:15:00Z",
  },
  {
    id: "qa-t2",
    request: "Синхронизируй расписание с Google Calendar",
    status: "failed",
    steps: 3,
    error:
      "Google Calendar API вернул 401 Unauthorized: срок действия OAuth-токена истёк. Переподключите календарь в разделе «Календарь».",
    startedAt: "2026-12-24T09:02:00Z",
  },
  {
    id: "qa-t3",
    request: "Проверь статус умного дома и выключи свет в кабинете",
    status: "failed",
    steps: 4,
    error:
      "MCP server home-assistant timed out after 15000ms while calling intent__HassTurnOff (target: light.office_ceiling). Check that the local Home Assistant instance at http://192.168.1.42:8123 is reachable and the long-lived access token is still valid.",
    startedAt: "2026-12-24T08:41:00Z",
  },
  {
    id: "qa-t4",
    request: "Поставь таймер на 25 минут",
    status: "running",
    steps: 1,
    error: null,
    startedAt: "2026-12-24T08:30:00Z",
  },
];

const QA_SHORTCUT_PROBLEMS = [
  {
    action: "clipboard" as const,
    label: "История буфера",
    shortcut: "Ctrl+Alt+V",
    reason: "«Ctrl+Alt+V» уже занято другой программой",
  },
];

const QA_SPEECH_MODELS: SpeechModel[] = [
  { id: "tinyasr", kind: "stt", label: "TinyASR", size: 33_400_935, installed: true },
  { id: "gigaam-v4", kind: "stt", label: "GigaAM v4", size: 166_999_918, installed: false },
  { id: "silero-vad", kind: "vad", label: "Silero VAD", size: 1_800_000, installed: true },
  { id: "pokka-mini", kind: "tts", label: "Pokka Mini", size: 157_375_037, installed: true },
];

const QA_MODEL_MOCK: ModelSectionQaMock = {
  models: {
    serverKind: "ollama",
    models: [
      {
        id: "qwen2.5:7b",
        vision: "no",
        tools: "yes",
        maxContext: 32768,
        loadedContext: 8192,
        state: "loaded",
        suitable: false,
        reason: "Контекст 8k < ~14k",
      },
      {
        id: "qwen2.5vl:7b",
        vision: "yes",
        tools: "yes",
        maxContext: 32768,
        loadedContext: 32768,
        state: "loaded",
        suitable: true,
        reason: null,
      },
      {
        id: "nomic-embed-text:latest",
        vision: "no",
        tools: "no",
        maxContext: 2048,
        loadedContext: null,
        state: null,
        suitable: false,
        reason: "Не вызывает инструменты",
      },
    ],
  },
  probe: {
    vision: "no",
    tools: "yes",
    context: { modelMax: 32768, loaded: 8192, needed: 14120, source: "ps" },
    verdict: "bad",
    summary: "Контекста 8k не хватает для инструкций и инструментов (нужно ~14k).",
    notes: [
      "Для вопросов про экран выберите модель с картинками (например Qwen-VL) в поле «Модель для экрана».",
      "В настройках Ollama поставьте Context length 32k или запустите с OLLAMA_CONTEXT_LENGTH=32768.",
    ],
    serverKind: "ollama",
  },
};

const SAMPLE_PLAN: PlanStep[] = [
  { id: "s1", title: "Снимок раскладки окон и диагностика ресурсов ПК", status: "done" },
  { id: "s2", title: "Тайлинг VS Code (65%) и браузера документации (35%)", status: "running" },
  { id: "s3", title: "Запуск сессии глубокого фокуса на 45 минут", status: "pending" },
  { id: "s4", title: "Голосовая сводка о готовности рабочего места", status: "pending" },
];

const SAMPLE_ITEMS: ChatItem[] = [
  {
    kind: "user",
    id: "u1",
    text: "Включи режим глубокой работы: разложи VS Code и браузер, проверь нагрузку ПК и доложи голосом.",
    attachments: [],
  },
  {
    kind: "tool",
    id: "t1",
    turnId: "turn-qa-1",
    tool: "system_diagnostics",
    title: "Диагностика ресурсов системы",
    status: "ok",
    args: { topProcesses: 5 },
    summary: "CPU 9% · ОЗУ 13,8 / 32 ГБ · C: свободно 418 ГБ",
  },
  {
    kind: "tool",
    id: "t2",
    turnId: "turn-qa-1",
    tool: "window_layout",
    title: "Тайлинг активных окон 65 / 35",
    status: "ok",
    args: { action: "tile_pair", ratio: "65:35", left: "Code.exe", right: "msedge.exe" },
    summary: "VS Code (слева 65%) · Браузер (справа 35%)",
  },
  {
    kind: "assistant",
    id: "a1",
    turnId: "turn-qa-1",
    text: "Рабочее место подготовлено:\n- **Окна**: `VS Code` и браузер выровнены в пропорции **65/35**, второстепенные окна свёрнуты.\n- **Система**: нагрузка процессора **9%**, свободно **18,2 ГБ** оперативной памяти.\n- **Фокус**: таймер на **45 минут** запущен.",
    streaming: false,
  },
];

/** `&text=1`: a reply with everything a model writes, to look at its text. */
const LONG_REPLY = `# Диагностика ПК

Компьютер в порядке, **одно место** требует внимания: на системном диске осталось мало места.

## Состояние

| Параметр | Состояние | Значение |
|---|---|---:|
| Процессор | Ryzen 7 5800X, загрузка обычная | 9% |
| Память | свободно больше половины | 18,2 ГБ |
| **Диск C:** | почти заполнен | 21 ГБ |
| Видеокарта | \`nvidia-smi\` ошибок не видит | 54 °C |

## Что сделать

1. Очистить временные файлы
   - папка \`%TEMP%\`: 6,4 ГБ
   - кэш браузера: 2,1 ГБ
     - профиль «Работа»
2. Перенести **Загрузки** на диск \`D:\`
3. Проверить снова через неделю

### Уже готово

- [x] Прочитал журнал системы
- [x] Проверил обновления
- [ ] Очистка ждёт вашего слова

> Перед очисткой закройте браузер, иначе часть кэша останется.

\`\`\`powershell
Get-PSDrive C | Select-Object Used, Free
\`\`\`

---

Подробнее в [справке Windows](https://support.microsoft.com/windows).`;

const CONFIRM_ITEM: ChatItem = {
  kind: "tool",
  id: "t-confirm",
  turnId: "turn-qa-1",
  tool: "shell",
  title: "Очистка кэша временных сборок (target/debug)",
  status: "awaiting",
  args: null,
  risk: "moderate",
  details: "Remove-Item -Recurse -Force .\\target\\debug\\incremental",
};

const FAILED_PLAN: PlanStep[] = [
  { id: "f1", title: "Чтение конфигурации проекта", status: "done" },
  { id: "f2", title: "Проверка статуса сборки и тестов", status: "failed" },
  { id: "f3", title: "Обновление отчёта в workspace", status: "pending" },
];

const RESILIENCE_ITEMS: ChatItem[] = [
  {
    kind: "assistant",
    id: "a-res-1",
    turnId: "turn-res-1",
    text: "## Итоги проверки\nКонфигурация прочитана без предупреждений, однако этап валидации завершился с ошибкой тайм-аута. Подробная трассировка доступна в разделе [Журнал сборки](https://example.com/build-log).",
    streaming: false,
  },
  {
    kind: "user",
    id: "u-res-1",
    text: "Повтори проверку только для модуля авторизации и покажи diff.",
    attachments: [],
  },
  {
    kind: "notice",
    id: "n-res-1",
    tone: "error",
    text: "Не удалось отправить запрос: проверьте API-ключ",
    retry: { text: "Проверь статус сборки и обнови отчёт", attachments: ["/tmp/report.pdf"] },
    providerError: true,
  },
];

const HIGH_RISK_CONFIRM_ITEM: ChatItem = {
  kind: "tool",
  id: "t-confirm-high",
  turnId: "turn-qa-1",
  tool: "shell",
  title: "Удаление каталога сборок (target/debug)",
  status: "awaiting",
  args: null,
  risk: "high",
  details: "Remove-Item -Recurse -Force .\\target\\debug",
};

const SAMPLE_CONVERSATIONS = [
  {
    id: "conv-qa-1",
    title: "Включи режим глубокой работы",
    preview: "Рабочее место подготовлено: VS Code и браузер выровнены 65/35, фокус на 45 минут запущен.",
    messageCount: 4,
    createdAt: new Date(Date.now() - 12 * 60_000).toISOString(),
    updatedAt: new Date(Date.now() - 2 * 60_000).toISOString(),
  },
  {
    id: "conv-qa-2",
    title: "Docker Compose для Postgres и Redis",
    preview: "Используйте docker compose up -d --build с healthcheck для PostgreSQL 16.",
    messageCount: 6,
    createdAt: new Date(Date.now() - 3 * 3_600_000).toISOString(),
    updatedAt: new Date(Date.now() - 2 * 3_600_000).toISOString(),
  },
  {
    id: "conv-qa-3",
    title: "Ускорение сборки Cargo и Rust FTS5",
    preview: "Включите sccache и lld linker в .cargo/config.toml для быстрого инкрементального билда.",
    messageCount: 5,
    createdAt: new Date(Date.now() - 28 * 3_600_000).toISOString(),
    updatedAt: new Date(Date.now() - 26 * 3_600_000).toISOString(),
  },
  {
    id: "conv-qa-4",
    title: "План на неделю и фокус-блоки",
    preview: "Добавил утренний слот 09:30–11:30 и перенёс созвон на четверг.",
    messageCount: 3,
    createdAt: new Date(Date.now() - 4 * 86_400_000).toISOString(),
    updatedAt: new Date(Date.now() - 3 * 86_400_000).toISOString(),
  },
];

function seedActiveWorkspace(withConfirm = false) {
  if (new URLSearchParams(window.location.search).get("text") === "1") {
    useAgent.setState({
      items: [
        { kind: "user", id: "u-text", text: "Проверь компьютер и скажи, что поправить", attachments: [] },
        { kind: "assistant", id: "a-text", turnId: "turn-text", text: LONG_REPLY, streaming: false },
      ],
      planSteps: [],
      activeTurn: null,
      phase: null,
      historyOpen: false,
    });
    return;
  }
  usePrefs.setState({
    fullControl: true,
    autoSpeakReplies: true,
  });
  useIsland.setState({ pendingAttachments: [] });
  const drawerParam =
    typeof window !== "undefined" && new URLSearchParams(window.location.search).get("drawer") === "1";
  useAgent.setState({
    status: { configured: true, provider: "DashScope", model: "qwen3.8-max", problem: null },
    activeTurn: null,
    phase: null,
    planTurnId: "turn-qa-1",
    planSteps: SAMPLE_PLAN,
    runningTool: null,
    awaitingCount: withConfirm ? 1 : 0,
    awaitingToolTitle: withConfirm && CONFIRM_ITEM.kind === "tool" ? CONFIRM_ITEM.title : null,
    items: withConfirm ? [...SAMPLE_ITEMS, CONFIRM_ITEM] : SAMPLE_ITEMS,
    activeConversationId: "conv-qa-1",
    conversations: SAMPLE_CONVERSATIONS,
    historyOpen: drawerParam,
  });
}

function seedResilienceWorkspace(withConfirm = false) {
  usePrefs.setState({
    fullControl: false,
    autoSpeakReplies: true,
  });
  useIsland.setState({
    pendingAttachments: [{ path: "/tmp/report.pdf", name: "report.pdf" }],
  });
  useAgent.setState({
    status: { configured: true, provider: "DashScope", model: "qwen3.8-max", problem: null },
    activeTurn: null,
    phase: null,
    planTurnId: "turn-res-1",
    planSteps: FAILED_PLAN,
    items: withConfirm ? [...RESILIENCE_ITEMS, HIGH_RISK_CONFIRM_ITEM] : RESILIENCE_ITEMS,
  });
}

function seedQuotaWorkspace() {
  usePrefs.setState({
    fullControl: false,
    autoSpeakReplies: false,
  });
  useAgent.setState({
    status: { configured: true, provider: "Jarvis Cloud", model: "deepseek-flash", problem: null },
    activeTurn: null,
    phase: null,
    planTurnId: null,
    planSteps: [],
    items: [
      {
        kind: "user",
        id: "u-quota",
        text: "Собери краткую сводку по новым задачам на сегодня.",
        attachments: [],
      },
      {
        kind: "notice",
        id: "n-quota",
        tone: "error",
        code: "jarvis_limit",
        text: "Дневной лимит Jarvis Cloud исчерпан (до 00:00 UTC).",
        resetAt: Date.now() + 5 * 3600 * 1000 + 24 * 60 * 1000 + 18 * 1000,
      },
    ],
  });
}

function seedEmptyWorkspace() {
  usePrefs.setState({
    fullControl: true,
    autoSpeakReplies: true,
  });
  useAgent.setState({
    status: { configured: true, provider: "DashScope", model: "qwen3.8-max", problem: null },
    activeTurn: null,
    phase: null,
    planTurnId: null,
    planSteps: [],
    runningTool: null,
    awaitingCount: 0,
    awaitingToolTitle: null,
    items: [],
  });
}

function IslandWorkspaceFrame() {
  const ttsSpeaking = useWorkspaceTts((s) => s.speaking);
  const level = useMotionValue(0);
  const zero = useMotionValue(0);
  const [vw, setVw] = useState(() => (typeof window !== "undefined" ? window.innerWidth : 1280));

  useEffect(() => {
    const onResize = () => setVw(window.innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);

  useEffect(() => {
    if (!ttsSpeaking) {
      level.set(0);
      return;
    }
    level.set(Math.max(0.28, workspaceTtsLevel.get()));
    return workspaceTtsLevel.on("change", (v) => {
      level.set(Math.max(0.28, v));
    });
  }, [ttsSpeaking, level]);

  const w = Math.min(548, Math.max(432, vw - 28));
  const h = 516;
  const s = 14;
  const r = bottomRadius(h);
  const d = notchPath(w, h, r, s);

  return (
    <div
      style={{
        position: "relative",
        width: "100%",
        height: "100%",
        background: "radial-gradient(90% 60% at 50% 0%, #1c2029 0%, #0d0f14 70%, #090a0d 100%)",
        overflow: "hidden",
      }}
    >
      <div
        className="island"
        style={{
          width: w,
          height: h,
          top: 0,
          left: "50%",
          translate: "-50% 0",
          position: "absolute",
        }}
      >
        <svg className="island-shape" style={{ width: w + s * 2, height: h, left: -s }} aria-hidden="true">
          <defs>
            <linearGradient id="qa-rim" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0" stopColor="#ffffff" stopOpacity="0" />
              <stop offset="0.6" stopColor="#ffffff" stopOpacity="0.05" />
              <stop offset="1" stopColor="#ffffff" stopOpacity="0.16" />
            </linearGradient>
            <radialGradient id="qa-sheen" cx="0.5" cy="0" r="0.9">
              <stop offset="0" stopColor="#1b1b20" />
              <stop offset="0.7" stopColor="#0a0a0d" />
              <stop offset="1" stopColor="#070709" />
            </radialGradient>
          </defs>
          <path d={d} fill="url(#qa-sheen)" stroke="url(#qa-rim)" strokeWidth={1} />
        </svg>

        <div className="island-clip" style={{ borderBottomLeftRadius: r, borderBottomRightRadius: r }}>
          <div className="island-content" style={{ width: w, height: h }}>
            <WorkspaceView visible />
          </div>
        </div>

        <div className="island-eyes" style={{ height: BROW_H }}>
          <Eyes mood={ttsSpeaking ? "speaking" : "attentive"} level={level} lookX={zero} lookY={0} scale={1} />
        </div>
      </div>
    </div>
  );
}

function getQaCloudMock(): ModelSectionQaMock {
  if (typeof window === "undefined") return {};
  const q = new URLSearchParams(window.location.search).get("quota") ?? "normal";
  if (q === "loading") return { cloudStatus: null, cloudStatusError: null, cloudStatusLoading: true };
  if (q === "error") {
    return {
      cloudStatus: null,
      cloudStatusError: "Нет связи с Jarvis Cloud. Проверьте подключение к интернету.",
      cloudStatusLoading: false,
    };
  }
  if (q === "none") {
    return { cloudStatus: { day: "2027-01-02", resetsIn: 3600, plan: null, chat: { used: 0, limit: 200 } } };
  }
  const plan = { until: Date.now() + 23 * 86_400_000, devices: 3 };
  if (q === "warn") {
    return {
      cloudStatus: {
        day: "2026-12-24",
        resetsIn: 4 * 3600 + 25 * 60,
        plan,
        chat: { used: 168, limit: 200 },
      },
    };
  }
  if (q === "limit") {
    return {
      cloudStatus: {
        day: "2026-12-24",
        resetsIn: 2 * 3600 + 12 * 60,
        plan,
        chat: { used: 200, limit: 200 },
      },
    };
  }
  return {
    cloudStatus: {
      day: "2026-12-24",
      resetsIn: 7 * 3600 + 42 * 60,
      plan,
      chat: { used: 42, limit: 200 },
    },
  };
}

function getInitialScene(): QaScene {
  if (typeof window === "undefined") return "workspace-active";
  const p = new URLSearchParams(window.location.search).get("scene");
  if (
    p === "workspace-empty" ||
    p === "workspace-resilience" ||
    p === "workspace-quota" ||
    p === "settings-general" ||
    p === "settings-voice" ||
    p === "settings-behaviour" ||
    p === "settings-skills" ||
    p === "settings-widgets" ||
    p === "settings-mcp" ||
    p === "settings-model" ||
    p === "settings-mode" ||
    p === "settings-accounts" ||
    p === "settings-persona" ||
    p === "settings-memory" ||
    p === "workspace-active"
  ) {
    return p;
  }
  return "workspace-active";
}

function QaWorkspaceApp() {
  const [scene, setScene] = useState<QaScene>(() => getInitialScene());
  const [withConfirm, setWithConfirm] = useState(false);

  useEffect(() => {
    void ensureWorkspaceFeeds();
    const initial = getInitialScene();
    if (initial === "workspace-empty") seedEmptyWorkspace();
    else if (initial === "workspace-resilience") seedResilienceWorkspace(false);
    else if (initial === "workspace-quota") seedQuotaWorkspace();
    else seedActiveWorkspace(false);
  }, []);

  const selectScene = (next: QaScene) => {
    setScene(next);
    if (next === "workspace-active") seedActiveWorkspace(withConfirm);
    if (next === "workspace-resilience") seedResilienceWorkspace(withConfirm);
    if (next === "workspace-empty") seedEmptyWorkspace();
    if (next === "workspace-quota") seedQuotaWorkspace();
  };

  const toggleConfirm = () => {
    const next = !withConfirm;
    setWithConfirm(next);
    if (scene === "workspace-resilience") {
      seedResilienceWorkspace(next);
    } else {
      setScene("workspace-active");
      seedActiveWorkspace(next);
    }
  };

  const showDock = typeof window === "undefined" || new URLSearchParams(window.location.search).get("dock") !== "0";

  return (
    <div style={{ width: "100vw", height: "100vh", position: "relative", overflow: "hidden" }}>
      {scene === "workspace-active" ||
      scene === "workspace-resilience" ||
      scene === "workspace-empty" ||
      scene === "workspace-quota" ? (
        <IslandWorkspaceFrame />
      ) : scene === "settings-general" ? (
        <SettingsApp
          key={scene}
          initialSection="general"
          qaShortcutProblems={QA_SHORTCUT_PROBLEMS}
          qaDiagnostics={QA_DIAGNOSTICS}
          qaPaths={{
            logPath: "C:\\Users\\User\\AppData\\Local\\dev.jarvis.desktop\\logs\\jarvis.log",
            dataPath: "C:\\Users\\User\\AppData\\Local\\dev.jarvis.desktop",
          }}
        />
      ) : scene === "settings-voice" ? (
        <SettingsApp
          key={scene}
          initialSection="voice"
          qaInitialProvider={{ mode: "cloud" }}
          qaSpeechModels={QA_SPEECH_MODELS}
        />
      ) : scene === "settings-mode" ? (
        <SettingsApp
          key={scene}
          initialSection="model"
          qaInitialProvider={{ mode: "cloud" }}
          qaModelMock={getQaCloudMock()}
        />
      ) : scene === "settings-accounts" ? (
        <SettingsApp
          key={scene}
          initialSection="model"
          qaInitialProvider={{ mode: "own", preset: "chatgpt", baseUrl: "", model: "gpt-6.3-astra" }}
          qaAccounts={{
            installed: true,
            signedIn: new URLSearchParams(location.search).get("account") !== "out",
            email: "user@example.com",
            plan: "plus",
            limits: [
              { usedPercent: 24, windowMins: 300 },
              { usedPercent: 7, windowMins: 10080 },
            ],
          }}
          qaAntigravity={{
            installed: new URLSearchParams(location.search).get("agy") !== "none",
            signedIn: new URLSearchParams(location.search).get("account") !== "out",
            plan: "Google AI Pro",
            limits: [
              { usedPercent: 12, windowMins: 300 },
              { usedPercent: 3, windowMins: 10080 },
            ],
          }}
        />
      ) : scene === "settings-skills" ? (
        <SettingsApp initialSection="skills" />
      ) : scene === "settings-widgets" ? (
        <SettingsApp key={scene} initialSection="widgets" />
      ) : scene === "settings-mcp" ? (
        <SettingsApp key={scene} initialSection="mcp" />
      ) : scene === "settings-model" ? (
        <SettingsApp
          key={scene}
          initialSection="model"
          qaInitialProvider={{ mode: "local", preset: "ollama", baseUrl: "", model: "qwen2.5:7b", visionModel: "" }}
          qaModelMock={QA_MODEL_MOCK}
          qaSpeechModels={QA_SPEECH_MODELS}
        />
      ) : scene === "settings-persona" ? (
        <SettingsApp initialSection="persona" />
      ) : scene === "settings-memory" ? (
        <SettingsApp initialSection="memory" qaTasks={QA_TASKS} />
      ) : (
        <SettingsApp key={scene} initialSection="behaviour" />
      )}

      {/* Compact QA Scene Switcher Dock */}
      {showDock && (
        <nav
          aria-label="Переключатель сцен QA"
          style={{
            position: "fixed",
            bottom: 14,
            left: "50%",
            transform: "translateX(-50%)",
            zIndex: 9999,
            display: "flex",
            flexWrap: "wrap",
            alignItems: "center",
            gap: 6,
            padding: "6px 8px",
            borderRadius: 999,
            background: "rgba(12, 12, 15, 0.92)",
            border: "1px solid rgba(255, 255, 255, 0.14)",
            boxShadow: "0 14px 36px rgba(0, 0, 0, 0.55)",
            backdropFilter: "blur(12px)",
          }}
        >
          {(
            [
              ["workspace-active", "1 · Чат + План + TTS"],
              ["workspace-resilience", "1b · Ошибки и полировка"],
              ["workspace-empty", "2 · Пустой чат + Сценарии"],
              ["settings-general", "3 · Основное (Клавиши)"],
              ["settings-voice", "4 · Голос"],
              ["settings-behaviour", "4 · Настройки: Автопилот"],
              ["settings-skills", "5 · Сценарии и навыки"],
              ["settings-widgets", "5 · Виджеты"],
              ["settings-mcp", "5 · Подключения"],
              ["settings-model", "6 · Локальная модель"],
              ["settings-persona", "7 · Настройки: Облик и Характер"],
              ["settings-memory", "8 · Настройки: Память и уроки"],
              ["settings-mode", "9 · Режим работы"],
              ["settings-accounts", "9 · Аккаунты"],
            ] as [QaScene, string][]
          ).map(([id, label]) => {
            const on = scene === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => selectScene(id)}
                style={{
                  height: 26,
                  padding: "0 11px",
                  borderRadius: 999,
                  fontSize: 11.5,
                  fontWeight: 560,
                  background: on ? "#f2f2f0" : "transparent",
                  color: on ? "#08080a" : "#a4a4aa",
                }}
              >
                {label}
              </button>
            );
          })}

          {(scene === "workspace-active" || scene === "workspace-resilience" || scene === "workspace-empty") && (
            <button
              type="button"
              onClick={toggleConfirm}
              style={{
                height: 26,
                padding: "0 10px",
                borderRadius: 999,
                fontSize: 11,
                fontWeight: 560,
                background: withConfirm ? "rgba(255, 199, 0, 0.18)" : "rgba(255, 255, 255, 0.06)",
                color: withConfirm ? "#ffe27a" : "#a4a4aa",
                border: withConfirm ? "1px solid rgba(255, 199, 0, 0.45)" : "1px solid transparent",
              }}
            >
              {withConfirm ? "✓ Карточка разрешения" : "+ Карточка разрешения"}
            </button>
          )}
        </nav>
      )}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <>
    <LiveAnnouncer />
    <QaWorkspaceApp />
  </>,
);
