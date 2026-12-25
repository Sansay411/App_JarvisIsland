import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "../ui/Icon";
import { useLiveAnnouncer } from "../ui/LiveAnnouncer";
import { ipc } from "../lib/ipc";
import { useAgent, type ChatItem, type RetryPayload } from "../store/agent";
import { useArea } from "../store/area";
import { useIsland, type DroppedFile } from "../store/island";
import { usePrefs } from "../store/prefs";
import {
  ensureWorkspaceFeeds,
  hasTauri,
  stripMarkdownForSpeech,
  useWorkspaceTts,
  workspaceIpc,
} from "../lib/workspace-ipc";
import { type ChatItem, useAgent } from "../store/agent";
import { useArea } from "../store/area";
import { useIsland } from "../store/island";
import { usePrefs } from "../store/prefs";
import { toggleVoice, useVoice } from "../store/voice";
import { Icon } from "../ui/Icon";
import { Markdown } from "./Markdown";
import { HistoryDrawer } from "./HistoryDrawer";
import { ToolRow } from "./ToolRow";
import { MissionPlanCard } from "./MissionPlanCard";
import { RoutinesBar } from "./RoutinesBar";
import { ToolRow } from "./ToolRow";
import { LiveAudioBars, WsIcon } from "./WorkspaceIcons";
import {
  formatCountdown,
  formatLocalResetTime,
  pickQuickSwitchProvider,
  type QuickSwitchOption,
  type QuotaSettingsSnapshot,
} from "./quotaLimit";
import { JobsStrip } from "../island/views/JobsStrip";
import { toggleVoice, useVoice } from "../store/voice";
import "./workspace.css";

const PHASE_LABEL = { thinking: "Думает", acting: "Выполняет", verifying: "Проверяет" } as const;

/** Seconds left until `until` (epoch ms), ticking once a second. */
function useSecondsLeft(until: number | null): number {
  const [, tick] = useState(0);
  useEffect(() => {
    if (!until) return;
    const id = window.setInterval(() => tick((n) => n + 1), 1000);
    return () => window.clearInterval(id);
  }, [until]);
  return until ? Math.max(0, Math.ceil((until - Date.now()) / 1000)) : 0;
}

interface ComposerEditRequest {
  id: number;
  text: string;
  attachments: string[];
}

function toDroppedFile(path: string): DroppedFile {
  return { path, name: path.split(/[\\/]/).pop() || path };
}

function Composer({ visible, editRequest }: { visible: boolean; editRequest: ComposerEditRequest | null }) {
  const [text, setText] = useState("");
  const ref = useRef<HTMLTextAreaElement>(null);
  const handlingSubmitRef = useRef(false);
  const active = useAgent((s) => s.activeTurn);
  const send = useAgent((s) => s.send);
  const cancel = useAgent((s) => s.cancel);
  const failedDraft = useAgent((s) => s.failedDraft);
  const clearFailedDraft = useAgent((s) => s.clearFailedDraft);
  const attachments = useIsland((s) => s.pendingAttachments);
  const areaVoiceInvited = useIsland((s) => s.areaVoiceInvited);
  const setIsland = useIsland((s) => s.set);
  const pendingArea = useArea((s) => s.pending);
  const clearArea = useArea((s) => s.clear);
  const voiceState = useVoice((s) => s.state);
  const listeningInChat = voiceState === "listening" || voiceState === "hearing" || voiceState === "connecting";

  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional dependency list for effect/memo timing
  useEffect(() => {
    if (!visible) return;
    const focus = () => ref.current?.focus();
    window.addEventListener("jarvis:input-ready", focus);
    const id = window.requestAnimationFrame(focus);
    return () => {
      window.cancelAnimationFrame(id);
      window.removeEventListener("jarvis:input-ready", focus);
    };
  }, [visible, pendingArea?.id]);

  useEffect(() => {
    if (!failedDraft || handlingSubmitRef.current) return;
    setText((curr) => (curr.length === 0 ? failedDraft.text : curr));
    if (failedDraft.attachments.length > 0 && useIsland.getState().pendingAttachments.length === 0) {
      setIsland({ pendingAttachments: failedDraft.attachments.map(toDroppedFile) });
    }
    clearFailedDraft();
    window.requestAnimationFrame(() => ref.current?.focus());
  }, [failedDraft, clearFailedDraft, setIsland]);

  useEffect(() => {
    if (!editRequest) return;
    setText(editRequest.text);
    setIsland({ pendingAttachments: editRequest.attachments.map(toDroppedFile) });
    window.requestAnimationFrame(() => {
      const el = ref.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(el.value.length, el.value.length);
    });
  }, [editRequest, setIsland]);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    el.style.height = "0px";
    el.style.height = `${Math.min(el.scrollHeight, 104)}px`;
  }, [text]);

  useEffect(() => {
    const onRetrySucceeded = (e: Event) => {
      const detail = (e as CustomEvent<{ text?: string; attachments?: string[] }>).detail;
      if (!detail) return;
      if (detail.text) {
        setText((cur) => (cur.trim() === detail.text?.trim() ? "" : cur));
      }
      if (detail.attachments && detail.attachments.length > 0) {
        const sentPaths = new Set(detail.attachments);
        const current = useIsland.getState().pendingAttachments;
        const remaining = current.filter((a) => !sentPaths.has(a.path));
        if (remaining.length !== current.length) {
          setIsland({ pendingAttachments: remaining });
        }
      }
    };
    window.addEventListener("jarvis:retry-succeeded", onRetrySucceeded);
    return () => window.removeEventListener("jarvis:retry-succeeded", onRetrySucceeded);
  }, [setIsland]);

  const stopInvitedVoice = () => {
    if (areaVoiceInvited) {
      setIsland({ areaVoiceInvited: false });
      if (hasTauri()) {
        void invoke("voice_stop").catch(() => {});
      }
    }
  };

  const submit = async () => {
    const rawText = text;
    const t = rawText.trim();
    if ((!t && !pendingArea) || active) return;
    const submittedAttachments = attachments;
    stopInvitedVoice();
    setText("");
    setIsland({ pendingAttachments: [] });
    handlingSubmitRef.current = true;
    try {
      const outcome = await send(t || "Посмотри на выделенную область экрана.", submittedAttachments.map((a) => a.path));
      if (!outcome.ok && outcome.reason === "error") {
        clearFailedDraft();
        setText((curr) => (curr.length === 0 ? rawText : curr));
        if (submittedAttachments.length > 0 && useIsland.getState().pendingAttachments.length === 0) {
          setIsland({ pendingAttachments: submittedAttachments });
        }
        window.requestAnimationFrame(() => ref.current?.focus());
      }
    } finally {
      handlingSubmitRef.current = false;
    }
  };

  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void submit();
    }
  };

  return (
    <div className="composer">
      {(pendingArea || attachments.length > 0) && (
        <div className="attachments">
          {pendingArea && (
            <span
              className="chip chip-area"
              title={
                pendingArea.windowTitle
                  ? `${pendingArea.windowTitle} · ${pendingArea.width}×${pendingArea.height}`
                  : `Область экрана ${pendingArea.width}×${pendingArea.height}`
              }
            >
              <img className="chip-area-thumb" src={pendingArea.thumbDataUrl} alt="" />
              <span className="chip-area-text">
                Область {pendingArea.width}×{pendingArea.height}
              </span>
              <button
                type="button"
                className="icon-btn"
                aria-label="Убрать область"
                onClick={() => {
                  stopInvitedVoice();
                  void clearArea();
                }}
              >
                <Icon name="close" size={11} />
              </button>
            </span>
          )}
          {attachments.map((a) => (
            <span key={a.path} className="chip" title={a.path}>
              <Icon name="file" size={13} />
              <span className="chip-name">{a.name}</span>
              <button
                type="button"
                className="icon-btn"
                aria-label={`Убрать ${a.name}`}
                onClick={() => setIsland({ pendingAttachments: attachments.filter((x) => x.path !== a.path) })}
              >
                <Icon name="close" size={11} />
              </button>
            </span>
          ))}
        </div>
      )}
      <div className="composer-box">
        <textarea
          ref={ref}
          rows={1}
          value={text}
          aria-label={pendingArea ? "Вопрос про выделенную область экрана" : "Сообщение для Джарвиса"}
          placeholder={pendingArea ? "Что спросить про эту область?" : "Вопрос или задача для Джарвиса…"}
          onChange={(e) => {
            if (e.target.value.length > 0) stopInvitedVoice();
            setText(e.target.value);
          }}
          onKeyDown={onKey}
          spellCheck
        />
        <button
          type="button"
          className="mic-btn"
          onClick={() => {
            stopInvitedVoice();
            void useArea.getState().openPicker();
          }}
          aria-label="Выделить область экрана"
          title="Выделить область экрана (Ctrl+Alt+A)"
        >
          <Icon name="area" size={16} />
        </button>
        <button
          type="button"
          className={`mic-btn${listeningInChat ? " is-listening" : ""}`}
          onClick={() => {
            setIsland({ areaVoiceInvited: false });
            void toggleVoice();
          }}
          aria-label={listeningInChat ? "Слушаю — нажмите, чтобы выключить" : "Голосовой режим"}
          title={listeningInChat ? "Слушаю — можно говорить или печатать" : "Голосовой режим"}
        >
          <Icon name="mic" size={16} />
        </button>
        {active ? (
          <button
            type="button"
            className="send-btn is-stop"
            onClick={() => void cancel()}
            aria-label="Остановить"
            title="Остановить выполнение"
          >
            <Icon name="stop" size={14} />
          </button>
        ) : (
          <button type="button" className="send-btn" onClick={() => void submit()} disabled={!text.trim() && !pendingArea} aria-label="Отправить" title="Отправить (Enter)">
            <Icon name="send" size={16} />
          </button>
        )}
      </div>
    </div>
  );
}

function UserMessage({
  item,
  editDisabled,
  onEdit,
}: {
  item: Extract<ChatItem, { kind: "user" }>;
  editDisabled: boolean;
  onEdit: (text: string, attachments: string[]) => void;
}) {
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(item.text);
    } catch {
      /* ignore in restricted frame */
    }
    setCopied(true);
    window.setTimeout(() => setCopied(false), 1800);
  };

  return (
    <div className="msg-user">
      <div className="bubble">{item.text}</div>
      {(item.area || item.attachments.length > 0) && (
        <div className="msg-attachments">
          {item.area && (
            <span className="chip chip-area is-sent" title={`Область ${item.area.width}×${item.area.height}`}>
              <img className="chip-area-thumb" src={item.area.thumbDataUrl} alt="" />
              <span className="chip-area-text">
                Область {item.area.width}×{item.area.height}
              </span>
            </span>
          )}
          {item.attachments.map((p) => (
            <span key={p} className="chip" title={p}>
              <Icon name="file" size={12} />
              <span className="chip-name">{p.split(/[\\/]/).pop()}</span>
            </span>
          ))}
        </div>
      )}
      <div className="msg-actions msg-user-actions">
        <button
          type="button"
          className={`msg-action-btn${copied ? " is-copied" : ""}`}
          onClick={() => void handleCopy()}
          aria-label="Скопировать сообщение"
        >
          <WsIcon name={copied ? "check" : "copy"} size={12} />
          <span>{copied ? "Скопировано" : "Копировать"}</span>
        </button>
        <button
          type="button"
          className="msg-action-btn"
          onClick={() => onEdit(item.text, item.attachments)}
          disabled={editDisabled}
          aria-label="Редактировать сообщение"
        >
          <WsIcon name="edit" size={12} />
          <span>Изменить</span>
        </button>
      </div>
    </div>
  );
}

const AssistantMessage = memo(function AssistantMessage({
  item,
  speakingId,
  onSpeakStart,
  onRegenerate,
  regenerateDisabled,
}: {
  item: Extract<ChatItem, { kind: "assistant" }>;
  speakingId: string | null;
  onSpeakStart: (id: string, text: string) => void;
  onRegenerate?: () => void;
  regenerateDisabled?: boolean;
}) {
  const ttsSpeaking = useWorkspaceTts((s) => s.speaking);
  const ttsText = useWorkspaceTts((s) => (s.speaking ? s.text : ""));
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">("idle");
  const copyTimer = useRef<number | undefined>(undefined);

  useEffect(() => () => window.clearTimeout(copyTimer.current), []);

  const cleaned = ttsSpeaking && !item.streaming ? stripMarkdownForSpeech(item.text) : "";
  const prefixMatch =
    ttsSpeaking &&
    !item.streaming &&
    cleaned.length > 0 &&
    ttsText.length > 0 &&
    cleaned.slice(0, 28).toLowerCase() === ttsText.slice(0, 28).toLowerCase();
  const isSpeaking = ttsSpeaking && !item.streaming && (speakingId === item.id || prefixMatch);

  const handleToggleSpeak = () => {
    if (isSpeaking) {
      void workspaceIpc.tts.stop();
    } else {
      onSpeakStart(item.id, item.text);
    }
  };

  const handleCopy = async () => {
    window.clearTimeout(copyTimer.current);
    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error("Clipboard API unavailable");
      }
      await navigator.clipboard.writeText(item.text);
      setCopyState("copied");
    } catch {
      setCopyState("failed");
    }
    copyTimer.current = window.setTimeout(() => setCopyState("idle"), 1800);
  };

  return (
    <div className={`msg-assistant${item.streaming ? " is-streaming" : ""}${isSpeaking ? " is-speaking" : ""}`}>
      <Markdown text={item.text} />
      {!item.streaming && item.text.trim().length > 0 && (
        <div className="msg-actions">
          <button
            type="button"
            className={`msg-action-btn${isSpeaking ? " is-active" : ""}`}
            onClick={handleToggleSpeak}
            aria-label={isSpeaking ? "Остановить озвучку" : "Озвучить сообщение"}
          >
            {isSpeaking ? (
              <>
                <LiveAudioBars active />
                <span>Стоп</span>
              </>
            ) : (
              <>
                <WsIcon name="speaker" size={12} />
                <span>Озвучить</span>
              </>
            )}
          </button>

          <button
            type="button"
            className={`msg-action-btn${copyState === "copied" ? " is-copied" : copyState === "failed" ? " is-copy-failed" : ""}`}
            onClick={() => void handleCopy()}
            aria-label="Скопировать ответ"
          >
            {copyState === "failed" ? (
              <Icon name="alert" size={12} />
            ) : (
              <WsIcon name={copyState === "copied" ? "check" : "copy"} size={12} />
            )}
            <span>
              {copyState === "copied" ? "Скопировано" : copyState === "failed" ? "Не удалось" : "Копировать"}
            </span>
          </button>

          {onRegenerate && (
            <button
              type="button"
              className="msg-action-btn"
              onClick={onRegenerate}
              disabled={regenerateDisabled}
              aria-label="Повторить ответ"
            >
              <WsIcon name="repeat" size={12} />
              <span>Повторить</span>
            </button>
          )}
        </div>
      )}
    </div>
  );
});

type ToolItem = Extract<ChatItem, { kind: "tool" }>;
type Row = { kind: "item"; item: ChatItem } | { kind: "tools"; id: string; tools: ToolItem[] };

const EMPTY_ITEMS: ChatItem[] = [];
const EMPTY_ROWS: Row[] = [];

/** Consecutive finished tool steps fold into one line; a step still running,
 *  waiting for permission, or carrying an inline explanation card stays on its own. */
export function groupRows(items: ChatItem[]): Row[] {
  const rows: Row[] = [];
  let run: ToolItem[] = [];
  const flush = () => {
    if (run.length === 1) rows.push({ kind: "item", item: run[0]! });
    else if (run.length > 1) rows.push({ kind: "tools", id: run[0]!.id, tools: run });
    run = [];
  };
  for (const it of items) {
    const inlineCard =
      it.kind === "tool" && it.status === "ok" && (it.tool === "explain_card" || it.card !== undefined);
    if (it.kind === "tool" && it.status !== "running" && it.status !== "awaiting" && !inlineCard) {
      run.push(it);
      continue;
    }
    flush();
    rows.push({ kind: "item", item: it });
  }
  flush();
  return rows;
}

function plural(n: number, one: string, few: string, many: string): string {
  const d = n % 10;
  const h = n % 100;
  if (d === 1 && h !== 11) return one;
  if (d >= 2 && d <= 4 && (h < 12 || h > 14)) return few;
  return many;
}

const ToolGroup = memo(
  function ToolGroup({ tools }: { tools: ToolItem[] }) {
    const [open, setOpen] = useState(false);
    const failed = tools.filter((t) => t.status === "failed").length;
    const titles = tools.map((t) => t.title).join(", ");
    return (
      <div className={`tool-group${open ? " is-open" : ""}`}>
        <button type="button" className="tool-group-line" onClick={() => setOpen((o) => !o)} aria-expanded={open}>
          <span className="tool-group-count">
            {tools.length} {plural(tools.length, "действие", "действия", "действий")}
            {failed > 0 && <span className="tool-group-failed">, {failed} с ошибкой</span>}
          </span>
          <span className="tool-group-titles">{titles}</span>
          <span className={`tool-chevron${open ? " is-open" : ""}`}>
            <WsIcon name="chevronRight" size={12} />
          </span>
        </button>
        {open && (
          <div className="tool-group-list">
            {tools.map((t) => (
              <ToolRow key={t.id} item={t} />
            ))}
          </div>
        )}
      </div>
    );
  },
  (prev, next) => prev.tools.length === next.tools.length && prev.tools.every((t, i) => t === next.tools[i]),
);

/** Show the starter routine deck until the user starts a real turn
 *  (keeping it visible below passive assistant greetings and notices). */
export function shouldShowStarterDeck(items: readonly ChatItem[], activeTurn: string | null): boolean {
  if (activeTurn !== null) return false;
  return !items.some(
    (it) => it.kind === "user" || it.kind === "tool" || (it.kind === "assistant" && it.streaming),
  );
}

function QuotaLimitNotice({ item }: { item: Extract<ChatItem, { kind: "notice" }> }) {
  const secondsLeft = useSecondsLeft(item.resetAt ?? null);
  const loadStatus = useAgent((s) => s.loadStatus);
  const [quickSwitch, setQuickSwitch] = useState<QuickSwitchOption | null>(null);
  const [switching, setSwitching] = useState(false);
  const [switchedLabel, setSwitchedLabel] = useState<string | null>(null);
  const [switchError, setSwitchError] = useState<string | null>(null);

  useEffect(() => {
    if (!hasTauri()) return;
    let alive = true;
    void invoke<QuotaSettingsSnapshot>("settings_get")
      .then((view) => {
        if (!alive) return;
        setQuickSwitch(pickQuickSwitchProvider(view));
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);

  const handleQuickSwitch = async () => {
    if (!quickSwitch || switching || !hasTauri()) return;
    setSwitching(true);
    setSwitchError(null);
    try {
      await invoke("settings_save", { settings: quickSwitch.nextSettings });
      await loadStatus();
      setSwitchedLabel(quickSwitch.label);
    } catch {
      setSwitchError("Не удалось переключить модель. Откройте настройки.");
    } finally {
      setSwitching(false);
    }
  };

  return (
    <div className="quota-notice" role="status">
      <div className="quota-notice-head">
        <span className="quota-notice-icon" aria-hidden="true">
          <Icon name="alert" size={14} />
        </span>
        <span className="quota-notice-title">Дневной лимит Jarvis Cloud исчерпан</span>
      </div>

      {item.resetAt !== undefined ? (
        <p className="quota-notice-reset">
          {secondsLeft > 0 ? (
            <>
              Обновится {formatLocalResetTime(item.resetAt)}{" "}
              <span className="quota-notice-countdown">· через {formatCountdown(secondsLeft)}</span>
            </>
          ) : (
            "Лимит должен обновиться — можно попробовать отправить запрос снова."
          )}
        </p>
      ) : (
        <p className="quota-notice-reset">Бесплатный дневной лимит исчерпан. Можно продолжить со своим ключом или локальной моделью.</p>
      )}

      <p className="quota-notice-sub">
        Подключите свой API-ключ (Gemini, DeepSeek, OpenAI) или локальную модель Ollama — и настройте запасную модель для автоматического переключения.
      </p>

      {switchError && <p className="quota-notice-err">{switchError}</p>}

      <div className="quota-notice-actions">
        <button
          type="button"
          className="btn btn-solid quota-notice-btn"
          onClick={() => {
            if (hasTauri()) void invoke("settings_open");
          }}
        >
          Открыть настройки модели
        </button>
        {switchedLabel ? (
          <span className="quota-notice-switched">Переключено на {switchedLabel}</span>
        ) : quickSwitch ? (
          <button
            type="button"
            className="btn quota-notice-btn"
            disabled={switching}
            onClick={() => void handleQuickSwitch()}
          >
            {switching ? "Переключаю…" : `Переключиться на ${quickSwitch.label}`}
          </button>
        ) : null}
      </div>
    </div>
  );
}

function EmptyState() {
  const status = useAgent((s) => s.status);
  if (status && !status.configured) {
    return (
      <div className="empty">
        <p className="empty-title">Подключите модель, чтобы начать</p>
        <p className="empty-text">{status.problem ?? "Укажите провайдера ИИ и API-ключ в настройках."}</p>
        <button
          type="button"
          className="btn btn-solid"
          onClick={() => void ipc.settings.open("model")}
        >
          Открыть настройки
        </button>
      </div>
    );
  }
  return <RoutinesBar variant="empty" />;
}

export const WorkspaceView = memo(function WorkspaceView({ visible = true }: { visible?: boolean }) {
  const items = useAgent((s) => (visible ? s.items : EMPTY_ITEMS));
  const phase = useAgent((s) => s.phase);
  const active = useAgent((s) => s.activeTurn);
  const status = useAgent((s) => s.status);
  const planSteps = useAgent((s) => s.planSteps);
  const waitLeft = useSecondsLeft(useAgent((s) => s.waitUntil));
  const send = useAgent((s) => s.send);
  const newConversation = useAgent((s) => s.newConversation);
  const retryNotice = useAgent((s) => s.retryNotice);
  const historyOpen = useAgent((s) => s.historyOpen);
  const setHistoryOpen = useAgent((s) => s.setHistoryOpen);
  const exportConversation = useAgent((s) => s.exportConversation);
  const set = useIsland((s) => s.set);

  const fullControl = usePrefs((s) => s.fullControl);
  const autoSpeakReplies = usePrefs((s) => s.autoSpeakReplies);
  const setAutoSpeakReplies = usePrefs((s) => s.setAutoSpeakReplies);

  const ttsSpeaking = useWorkspaceTts((s) => s.speaking);
  const [speakingMsgId, setSpeakingMsgId] = useState<string | null>(null);
  const [editRequest, setEditRequest] = useState<ComposerEditRequest | null>(null);
  const editSeq = useRef(0);
  const [confirmNewChat, setConfirmNewChat] = useState(false);
  const [chatExported, setChatExported] = useState(false);

  const body = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const hasThread = items.length > 0 || planSteps.length > 0;

  const rows = useMemo(() => (visible ? groupRows(items) : EMPTY_ROWS), [visible, items]);
  const { announce } = useLiveAnnouncer();

  const announcedIds = useRef<Set<string>>(new Set(items.map((it) => it.id)));
  const seenStreamingIds = useRef<Set<string>>(
    new Set(items.filter((it) => it.kind === "assistant" && it.streaming).map((it) => it.id)),
  );
  const lastBusyRef = useRef<string | null>(null);
  const wasRateLimitedRef = useRef(false);

  useEffect(() => {
    void ensureWorkspaceFeeds();
  }, []);

  useEffect(() => {
    if (!visible && historyOpen) {
      setHistoryOpen(false);
    }
  }, [visible, historyOpen, setHistoryOpen]);

  useEffect(() => {
    if (!visible) return;
    const onKeyDown = (e: globalThis.KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setHistoryOpen(!useAgent.getState().historyOpen);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [visible, setHistoryOpen]);

  useEffect(() => {
    if (!ttsSpeaking) setSpeakingMsgId(null);
  }, [ttsSpeaking]);

  useEffect(() => {
    if (!confirmNewChat) return;
    if (active || !hasThread || !visible) {
      setConfirmNewChat(false);
      return;
    }
    const id = window.setTimeout(() => setConfirmNewChat(false), 4000);
    return () => window.clearTimeout(id);
  }, [confirmNewChat, active, hasThread, visible]);
    if (!active) {
      lastBusyRef.current = null;
      wasRateLimitedRef.current = false;
      return;
    }
    if (waitLeft > 0) {
      if (!wasRateLimitedRef.current) {
        wasRateLimitedRef.current = true;
        announce(`Лимит запросов, ожидание ${waitLeft} секунд`, "polite");
      }
      return;
    }
    wasRateLimitedRef.current = false;
    const label = phase ? `${PHASE_LABEL[phase]}…` : "Думает…";
    if (lastBusyRef.current !== label) {
      lastBusyRef.current = label;
      announce(label, "polite");
    }
  }, [active, phase, waitLeft, announce]);

  useEffect(() => {
    for (const it of items) {
      if (it.kind === "assistant") {
        if (it.streaming) {
          seenStreamingIds.current.add(it.id);
          continue;
        }
        if (announcedIds.current.has(it.id)) continue;
        // Skip historical messages loaded asynchronously (turnId === "") unless seen streaming.
        if (!it.turnId && !seenStreamingIds.current.has(it.id)) {
          announcedIds.current.add(it.id);
          continue;
        }
        const spoken = stripMarkdownForSpeech(it.text) || it.text.trim();
        if (spoken) {
          announcedIds.current.add(it.id);
          seenStreamingIds.current.delete(it.id);
          announce(spoken, "polite");
        }
      } else if (it.kind === "notice") {
        if (announcedIds.current.has(it.id)) continue;
        announcedIds.current.add(it.id);
        announce(it.text, it.tone === "error" ? "assertive" : "polite");
      }
    }
  }, [items, announce]);

  useLayoutEffect(() => {
    const el = body.current;
    if (visible && el && stick.current) el.scrollTop = el.scrollHeight;
  }, [items, planSteps, visible]);

  const handleSpeakMessage = useCallback((id: string, text: string) => {
    setSpeakingMsgId(id);
    void workspaceIpc.tts.speak(text, { interrupt: true });
  }, []);

  const showStarterDeck = shouldShowStarterDeck(items, active);

  const handleEditUserMessage = (text: string, attachments: string[]) => {
    if (active) return;
    setEditRequest({ id: ++editSeq.current, text, attachments });
  };

  const precedingPromptByAssistantId = new Map<string, RetryPayload>();
  let lastUserPrompt: RetryPayload | null = null;
  for (const item of items) {
    if (item.kind === "user") {
      lastUserPrompt = { text: item.text, attachments: item.attachments };
    } else if (item.kind === "assistant" && lastUserPrompt) {
      precedingPromptByAssistantId.set(item.id, lastUserPrompt);
    }
  }

  const handleExportChat = async () => {
    try {
      const md = await exportConversation();
      await navigator.clipboard.writeText(md);
      setChatExported(true);
      window.setTimeout(() => setChatExported(false), 1800);
    } catch {
      /* ignore clipboard restrictions */
    }
  };

  const statusText =
    active && waitLeft > 0 ? `Лимит · ${waitLeft} с` : active && phase ? `${PHASE_LABEL[phase]}…` : "Думает…";

  return (
    <div className="view view-workspace">
      <div className="brow ws-brow">
        <div className="ws-brow-left">
          <button
            type="button"
            className={`icon-btn ws-history-btn${historyOpen ? " is-open" : ""}`}
            aria-label="История разговоров"
            aria-expanded={historyOpen}
            title="История разговоров (Ctrl+K)"
            onClick={() => setHistoryOpen(!historyOpen)}
          >
            <WsIcon name="history" size={15} />
          </button>
          {confirmNewChat ? (
            <div className="ws-new-confirm" role="group" aria-label="Подтвердить новый разговор">
              <button
                type="button"
                className="ws-new-confirm-btn"
                onClick={() => {
                  setConfirmNewChat(false);
                  void newConversation();
                }}
                aria-label="Подтвердить очистку разговора"
              >
                Очистить?
              </button>
              <button
                type="button"
                className="ws-new-cancel-btn"
                onClick={() => setConfirmNewChat(false)}
                aria-label="Отменить"
                title="Отменить"
              >
                <Icon name="close" size={11} />
              </button>
            </div>
          ) : (
            <button
              type="button"
              className="icon-btn"
              aria-label="Новый разговор"
              title="Новый разговор"
              onClick={() => {
                if (hasThread) setConfirmNewChat(true);
                else void newConversation();
              }}
              disabled={!!active || !hasThread}
            >
              <Icon name="plus" size={15} />
            </button>
          )}
          {active ? (
            <span className="ws-status is-busy" title={statusText}>
              <span className="ws-status-dot" />
              {statusText}
            </span>
          ) : !confirmNewChat && fullControl ? (
            <span className="ws-autopilot-mark" title="Автопилот включён: Джарвис действует сам. Выключить — в Настройках">
              <WsIcon name="bolt" size={12} />
            </span>
          ) : null}
        </div>

        {/* Center 72px clear zone reserved for Jarvis's Eyes on the Island brow */}
        <div className="ws-brow-center" aria-hidden="true" />

        <div className="ws-brow-right">
          {ttsSpeaking && (
            <button
              type="button"
              className="ws-stop-tts-pill"
              onClick={() => void workspaceIpc.tts.stop()}
              title="Остановить озвучку"
              aria-label="Остановить озвучку"
            >
              <LiveAudioBars active />
            </button>
          )}
          <button
            type="button"
            className={`icon-btn ws-export-btn${chatExported ? " is-copied" : ""}`}
            aria-label="Экспортировать чат в Markdown"
            title={chatExported ? "Markdown скопирован" : "Экспортировать чат в Markdown"}
            onClick={() => void handleExportChat()}
            disabled={items.length === 0}
          >
            <WsIcon name={chatExported ? "check" : "export"} size={14} />
          </button>
          <button
            type="button"
            role="switch"
            aria-checked={autoSpeakReplies}
            className={`icon-btn ws-autospeak${autoSpeakReplies ? " is-on" : ""}`}
            onClick={() => void setAutoSpeakReplies(!autoSpeakReplies)}
            title={autoSpeakReplies ? "Ответы озвучиваются — выключить" : "Озвучивать ответы"}
            aria-label="Озвучивать ответы"
          >
            <WsIcon name={autoSpeakReplies ? "speaker" : "speakerOff"} size={15} />
          </button>
          <button
            type="button"
            className="icon-btn"
            aria-label="Настройки"
            title="Настройки Джарвиса"
            onClick={() => {
              if (hasTauri()) void invoke("settings_open");
            }}
          >
            <Icon name="settings" size={15} />
          </button>
          <button
            type="button"
            className="icon-btn"
            aria-label="Свернуть"
            title="Свернуть (Esc)"
            onClick={() => set({ workspaceOpen: false, hovered: false })}
          >
            <Icon name="collapse" size={15} />
          </button>
        </div>
      </div>

      {planSteps.length > 0 && (
        <div className="ws-plan-slot">
          <MissionPlanCard steps={planSteps} />
        </div>
      )}

      <div
        ref={body}
        className="ws-body scroll"
        role="log"
        aria-live="off"
        aria-label="История разговора"
        onScroll={(e) => {
          if (!visible) return;
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        {visible ? (
          <>
            {items.length > 0 &&
              rows.map((row) => {
                if (row.kind === "tools") return <ToolGroup key={row.id} tools={row.tools} />;
                const it = row.item;
                switch (it.kind) {
                  case "user":
                    return (
                      <UserMessage
                        key={it.id}
                        item={it}
                        editDisabled={!!active}
                        onEdit={handleEditUserMessage}
                      />
                    );
                  case "assistant": {
                    const retryPrompt = precedingPromptByAssistantId.get(it.id);
                    return (
                      <AssistantMessage
                        key={it.id}
                        item={it}
                        speakingId={speakingMsgId}
                        onSpeakStart={handleSpeakMessage}
                        onRegenerate={
                          retryPrompt
                            ? () => {
                                if (!active) void send(retryPrompt.text, retryPrompt.attachments);
                              }
                            : undefined
                        }
                        regenerateDisabled={!!active}
                      />
                    );
                  }
                  case "tool":
                    return <ToolRow key={it.id} item={it} />;
                  case "notice": {
                    if (it.code === "jarvis_limit") {
                      return <QuotaLimitNotice key={it.id} item={it} />;
                    }
                    const canRetry = it.tone === "error" && !!it.retry;
                    const showSettings = it.tone === "error" && (!!it.providerError || status?.configured === false);
                    const hasActions = canRetry || showSettings;
                    return (
                      <div key={it.id} className={`notice notice-${it.tone}${hasActions ? " has-actions" : ""}`}>
                        <div className="ws-notice-content">
                          {(it.tone === "error" || it.tone === "warn") && <Icon name="alert" size={14} className="ws-notice-icon" />}
                          <span className="ws-notice-text" title={it.text}>{it.text}</span>
                        </div>
                        {hasActions && (
                          <div className="ws-notice-actions">
                            {canRetry && (
                              <button
                                type="button"
                                className="ws-notice-btn ws-notice-retry-btn"
                                disabled={!!active}
                                onClick={() => void retryNotice(it.id)}
                                aria-label="Повторить запрос"
                              >
                                <WsIcon name="repeat" size={12} />
                                <span>Повторить</span>
                              </button>
                            )}
                            {showSettings && (
                              <button
                                type="button"
                                className="ws-notice-btn ws-notice-settings-btn"
                                onClick={() => {
                                  void ipc.settings.open("model");
                                }}
                              >
                                Настройки
                              </button>
                            )}
                          </div>
                        )}
                      </div>
                    );
                  }
                }
              })}
            {showStarterDeck && <EmptyState />}
          </>
        ) : null}
      </div>

      {items.length > 0 && <RoutinesBar variant="strip" />}
      <JobsStrip />
      <Composer visible={visible && !historyOpen} editRequest={editRequest} />
      <HistoryDrawer />
    </div>
  );
});
