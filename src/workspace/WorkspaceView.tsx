import { memo, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Icon } from "../ui/Icon";
import { useAgent, type ChatItem } from "../store/agent";
import { useArea } from "../store/area";
import { useIsland } from "../store/island";
import { usePrefs } from "../store/prefs";
import {
  ensureWorkspaceFeeds,
  hasTauri,
  stripMarkdownForSpeech,
  useWorkspaceTts,
  workspaceIpc,
} from "../lib/workspace-ipc";
import { Markdown } from "./Markdown";
import { ToolRow } from "./ToolRow";
import { MissionPlanCard } from "./MissionPlanCard";
import { RoutinesBar } from "./RoutinesBar";
import { LiveAudioBars, WsIcon } from "./WorkspaceIcons";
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

function Composer({ visible }: { visible: boolean }) {
  const [text, setText] = useState("");
  const ref = useRef<HTMLTextAreaElement>(null);
  const active = useAgent((s) => s.activeTurn);
  const send = useAgent((s) => s.send);
  const cancel = useAgent((s) => s.cancel);
  const attachments = useIsland((s) => s.pendingAttachments);
  const areaVoiceInvited = useIsland((s) => s.areaVoiceInvited);
  const setIsland = useIsland((s) => s.set);
  const pendingArea = useArea((s) => s.pending);
  const clearArea = useArea((s) => s.clear);
  const voiceState = useVoice((s) => s.state);
  const listeningInChat = voiceState === "listening" || voiceState === "hearing" || voiceState === "connecting";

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

  const submit = () => {
    const t = text.trim();
    if ((!t && !pendingArea) || active) return;
    const draftText = text;
    const draftAttachments = attachments;
    const payloadText = t || "Посмотри на выделенную область экрана.";
    stopInvitedVoice();
    setText("");
    setIsland({ pendingAttachments: [] });
    void send(payloadText, draftAttachments.map((a) => a.path)).then((ok) => {
      if (!ok) {
        setText((cur) => (cur.length === 0 ? draftText : cur));
        if (draftAttachments.length > 0) {
          useIsland.getState().addAttachments(draftAttachments);
        }
      }
    });
  };

  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      submit();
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
              {a.name}
              <button
                type="button"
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
          <button type="button" className="send-btn is-stop" onClick={() => void cancel()} aria-label="Остановить" title="Остановить выполнение">
            <Icon name="stop" size={14} />
          </button>
        ) : (
          <button type="button" className="send-btn" onClick={submit} disabled={!text.trim() && !pendingArea} aria-label="Отправить" title="Отправить (Enter)">
            <Icon name="send" size={16} />
          </button>
        )}
      </div>
    </div>
  );
}

function AssistantMessage({
  item,
  speakingId,
  onSpeakStart,
}: {
  item: Extract<ChatItem, { kind: "assistant" }>;
  speakingId: string | null;
  onSpeakStart: (id: string, text: string) => void;
}) {
  const ttsSpeaking = useWorkspaceTts((s) => s.speaking);
  const ttsText = useWorkspaceTts((s) => s.text);
  const [copyState, setCopyState] = useState<"idle" | "copied" | "failed">("idle");
  const copyTimer = useRef<number | undefined>(undefined);

  useEffect(() => () => window.clearTimeout(copyTimer.current), []);

  const cleaned = stripMarkdownForSpeech(item.text);
  const prefixMatch =
    ttsSpeaking &&
    cleaned.length > 0 &&
    ttsText.length > 0 &&
    cleaned.slice(0, 28).toLowerCase() === ttsText.slice(0, 28).toLowerCase();
  const isSpeaking = ttsSpeaking && (speakingId === item.id || prefixMatch);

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
        </div>
      )}
    </div>
  );
}

type ToolItem = Extract<ChatItem, { kind: "tool" }>;
type Row = { kind: "item"; item: ChatItem } | { kind: "tools"; id: string; tools: ToolItem[] };

/** Consecutive finished tool steps fold into one line; a step still running,
 *  waiting for permission, or carrying an inline explanation card stays on its own. */
function groupRows(items: ChatItem[]): Row[] {
  const rows: Row[] = [];
  let run: ToolItem[] = [];
  const flush = () => {
    if (run.length === 1) rows.push({ kind: "item", item: run[0]! });
    else if (run.length > 1) rows.push({ kind: "tools", id: run[0]!.id, tools: run });
    run = [];
  };
  for (const it of items) {
    const inlineCard = it.kind === "tool" && it.status === "ok" && (it.tool === "explain_card" || it.card !== undefined);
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
          onClick={() => {
            if (hasTauri()) void invoke("settings_open");
          }}
        >
          Открыть настройки
        </button>
      </div>
    );
  }
  return <RoutinesBar variant="empty" />;
}

export const WorkspaceView = memo(function WorkspaceView({ visible = true }: { visible?: boolean }) {
  const items = useAgent((s) => s.items);
  const phase = useAgent((s) => s.phase);
  const active = useAgent((s) => s.activeTurn);
  const status = useAgent((s) => s.status);
  const planSteps = useAgent((s) => s.planSteps);
  const waitLeft = useSecondsLeft(useAgent((s) => s.waitUntil));
  const newConversation = useAgent((s) => s.newConversation);
  const retryNotice = useAgent((s) => s.retryNotice);
  const set = useIsland((s) => s.set);

  const fullControl = usePrefs((s) => s.fullControl);
  const autoSpeakReplies = usePrefs((s) => s.autoSpeakReplies);
  const setAutoSpeakReplies = usePrefs((s) => s.setAutoSpeakReplies);

  const ttsSpeaking = useWorkspaceTts((s) => s.speaking);
  const [speakingMsgId, setSpeakingMsgId] = useState<string | null>(null);
  const [confirmNewChat, setConfirmNewChat] = useState(false);

  const body = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const hasThread = items.length > 0 || planSteps.length > 0;

  useEffect(() => {
    void ensureWorkspaceFeeds();
  }, []);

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

  useLayoutEffect(() => {
    const el = body.current;
    if (visible && el && stick.current) el.scrollTop = el.scrollHeight;
  }, [items, planSteps, visible]);

  const handleSpeakMessage = (id: string, text: string) => {
    setSpeakingMsgId(id);
    void workspaceIpc.tts.speak(text, { interrupt: true });
  };

  const statusText =
    active && waitLeft > 0
      ? `Лимит · ${waitLeft} с`
      : active && phase
        ? `${PHASE_LABEL[phase]}…`
        : "Думает…";

  return (
    <div className="view view-workspace">
      <div className="brow ws-brow">
        <div className="ws-brow-left">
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
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        {items.length === 0 ? (
          <EmptyState />
        ) : (
          groupRows(items).map((row) => {
            if (row.kind === "tools") return <ToolGroup key={row.id} tools={row.tools} />;
            const it = row.item;
            switch (it.kind) {
              case "user":
                return (
                  <div key={it.id} className="msg-user">
                    <div className="bubble">{it.text}</div>
                    {(it.area || it.attachments.length > 0) && (
                      <div className="msg-attachments">
                        {it.area && (
                          <span className="chip chip-area is-sent" title={`Область ${it.area.width}×${it.area.height}`}>
                            <img className="chip-area-thumb" src={it.area.thumbDataUrl} alt="" />
                            <span className="chip-area-text">
                              Область {it.area.width}×{it.area.height}
                            </span>
                          </span>
                        )}
                        {it.attachments.map((p) => (
                          <span key={p} className="chip" title={p}>
                            <Icon name="file" size={12} />
                            {p.split(/[\\/]/).pop()}
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                );
              case "assistant":
                return (
                  <AssistantMessage
                    key={it.id}
                    item={it}
                    speakingId={speakingMsgId}
                    onSpeakStart={handleSpeakMessage}
                  />
                );
              case "tool":
                return <ToolRow key={it.id} item={it} />;
              case "notice": {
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
                          >
                            Повторить
                          </button>
                        )}
                        {showSettings && (
                          <button
                            type="button"
                            className="ws-notice-btn ws-notice-settings-btn"
                            onClick={() => {
                              if (hasTauri()) void invoke("settings_open");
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
          })
        )}
      </div>

      <JobsStrip />
      <Composer visible={visible} />
    </div>
  );
});
