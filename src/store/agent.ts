// Conversation state for the workspace, fed by native agent events.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import type { EyeMood } from "../island/Eyes";
import type {
  AgentEvent,
  AgentPhase,
  AgentStatus,
  ConversationSearchHit,
  ConversationSummary,
  ConversationsList,
  HistoryMessage,
  PendingAreaPreview,
  PlanStep,
  PlanStepStatus,
  RiskLevel,
  SendResult,
} from "../lib/agent-types";
import { errorMessage, isAppError } from "../lib/ipc";
import { ensureWorkspaceFeeds, hasTauri, stripMarkdownForSpeech, workspaceIpc } from "../lib/workspace-ipc";
import { useArea } from "./area";
import { usePrefs } from "./prefs";
import { useVoice } from "./voice";

export type { PlanStep, PlanStepStatus };
export type ToolStatus = "running" | "ok" | "failed" | "awaiting" | "declined";

export interface RetryPayload {
  text: string;
  attachments: string[];
  area?: PendingAreaPreview | null;
}

export interface FailedDraft {
  id: string;
  text: string;
  attachments: string[];
}

export type SendOutcome = { ok: true } | { ok: false; reason: "busy" | "error"; error?: string };
export type ChatItem =
  | { kind: "user"; id: string; text: string; attachments: string[]; area?: PendingAreaPreview | null }
  | { kind: "assistant"; id: string; turnId: string; text: string; streaming: boolean }
  | {
      kind: "tool";
      id: string;
      turnId: string;
      tool: string;
      title: string;
      status: ToolStatus;
      args: unknown;
      summary?: string;
      error?: string | null;
      risk?: RiskLevel;
      details?: string;
      /** Last lines of live output while running. */
      progress?: string[];
      /** Normalized explanation card payload attached to `explain_card`. */
      card?: unknown;
      /** The screen as he saw it after the step. Only the newest one is kept. */
      preview?: string;
    }
  | {
      kind: "notice";
      id: string;
      tone: "error" | "info" | "warn";
      text: string;
      retry?: RetryPayload;
      providerError?: boolean;
      code?: string;
      resetAt?: number;
    };

export interface RunningToolInfo {
  tool: string;
  title: string;
}

const PROVIDER_ERROR_RE =
  /api[\s_-]*key|api[\s-]*ключ|провайдер|provider|настройк|модел[ьи]|не настроен|не подключ|подключите модель|unauthorized|invalid[\s_-]*api|authentication|токен|token|\b401\b|\b403\b|ollama|base[\s_-]*url|endpoint/i;

export function isProviderSetupError(message: string): boolean {
  return PROVIDER_ERROR_RE.test(message);
}

export interface AgentStore {
  items: ChatItem[];
  activeTurn: string | null;
  phase: AgentPhase | null;
  status: AgentStatus | null;
  flash: "happy" | "error" | null;
  /** Epoch ms until which the provider asked us to wait (rate limit). */
  waitUntil: number | null;
  /** Live multi-step mission plan published by the agent during a turn. */
  planSteps: PlanStep[];
  planTurnId: string | null;
  /** Active running tool (last tool item with status === "running"), maintained in O(1) for selectors. */
  runningTool: RunningToolInfo | null;
  /** Number of tool items currently awaiting user confirmation. */
  awaitingCount: number;
  /** Title of the most recent tool item awaiting user confirmation. */
  awaitingToolTitle: string | null;
  /** Last failed prompt + attachment paths saved for composer restoration. */
  failedDraft: FailedDraft | null;
  /** Conversation history drawer & FTS5 search state. */
  activeConversationId: string | null;
  conversations: ConversationSummary[];
  conversationsLoading: boolean;
  searchQuery: string;
  searchResults: ConversationSearchHit[];
  searchLoading: boolean;
  historyOpen: boolean;
  loadStatus: () => Promise<void>;
  loadHistory: () => Promise<void>;
  setHistoryOpen: (open: boolean) => void;
  loadConversations: () => Promise<void>;
  searchConversations: (query: string) => Promise<void>;
  switchConversation: (id: string) => Promise<void>;
  renameConversation: (id: string, title: string) => Promise<void>;
  deleteConversation: (id: string) => Promise<void>;
  exportConversation: (id?: string) => Promise<string>;
  send: (text: string, attachments: string[], displayText?: string) => Promise<SendOutcome>;
  retryNotice: (noticeId: string) => Promise<boolean>;
  cancel: () => Promise<void>;
  confirm: (callId: string, approved: boolean) => Promise<void>;
  newConversation: () => Promise<void>;
  clearPlan: () => void;
  clearFailedDraft: () => void;
}

let seq = 0;
const uid = () => `l${Date.now().toString(36)}${(seq++).toString(36)}`;
let flashTimer: number | undefined;
let searchSeq = 0;
/** Turns already reported finished: a fast turn can finish before the
 * `agent_send` reply arrives, and must not be marked active again by it. */
const finishedTurns: string[] = [];

function historyToChatItems(history: HistoryMessage[]): ChatItem[] {
  return history.map((m) =>
    m.role === "user"
      ? { kind: "user", id: uid(), text: m.text, attachments: [] }
      : m.role === "assistant"
        ? { kind: "assistant", id: uid(), turnId: "", text: m.text, streaming: false }
        : {
            kind: "tool",
            id: uid(),
            turnId: "",
            tool: m.card ? "explain_card" : "",
            title: m.toolTitle ?? "",
            status: m.toolOk ? "ok" : "failed",
            args: null,
            summary: m.text,
            card: m.card,
          },
  );
}

export function formatItemsAsMarkdown(title: string, items: ChatItem[]): string {
  const heading = title.trim() || "Разговор с JARVIS";
  let md = `# ${heading}\n`;
  for (const it of items) {
    if (it.kind === "user" && it.text.trim()) {
      md += `\n**Вы**\n\n${it.text.trim()}\n`;
    } else if (it.kind === "assistant" && it.text.trim()) {
      md += `\n**JARVIS**\n\n${it.text.trim()}\n`;
    }
  }
  return md;
}

function normalizeStepStatus(raw: string): PlanStepStatus {
  if (raw === "running" || raw === "in_progress" || raw === "active") return "running";
  if (raw === "done" || raw === "completed" || raw === "ok") return "done";
  if (raw === "failed" || raw === "error") return "failed";
  return "pending";
}

function deriveToolScalars(
  items: ChatItem[],
  prevRunningTool: RunningToolInfo | null,
): Pick<AgentStore, "runningTool" | "awaitingCount" | "awaitingToolTitle"> {
  let runningTool: RunningToolInfo | null = null;
  let awaitingCount = 0;
  let awaitingToolTitle: string | null = null;
  for (let i = 0; i < items.length; i++) {
    const it = items[i]!;
    if (it.kind !== "tool") continue;
    if (it.status === "running") {
      runningTool =
        prevRunningTool && prevRunningTool.tool === it.tool && prevRunningTool.title === it.title
          ? prevRunningTool
          : { tool: it.tool, title: it.title };
    } else if (it.status === "awaiting") {
      awaitingCount++;
      awaitingToolTitle = it.title;
    }
  }
  return { runningTool, awaitingCount, awaitingToolTitle };
}

export const useAgent = create<AgentStore>((set, get) => ({
  items: [],
  activeTurn: null,
  phase: null,
  status: null,
  flash: null,
  waitUntil: null,
  planSteps: [],
  planTurnId: null,
  runningTool: null,
  awaitingCount: 0,
  awaitingToolTitle: null,
  failedDraft: null,
  activeConversationId: null,
  conversations: [],
  conversationsLoading: false,
  searchQuery: "",
  searchResults: [],
  searchLoading: false,
  historyOpen: false,

  loadStatus: async () => {
    if (!hasTauri()) {
      set((s) => ({
        status: s.status ?? { configured: true, provider: "DashScope", model: "qwen3.8-max", problem: null },
      }));
      return;
    }
    try {
      set({ status: await invoke<AgentStatus>("agent_status") });
    } catch (e) {
      set({ status: { configured: false, provider: "", model: "", problem: errorMessage(e) } });
    }
  },

  loadHistory: async () => {
    if (!hasTauri()) return;
    try {
      const history = await invoke<HistoryMessage[]>("agent_history");
      const items = historyToChatItems(history);
      flushTextDelta();
      set({ items, runningTool: null, awaitingCount: 0, awaitingToolTitle: null });
    } catch {
      /* empty history is fine */
    }
  },

  setHistoryOpen: (open) => {
    set({ historyOpen: open });
    if (open) {
      void get().loadConversations();
    } else {
      searchSeq += 1;
      set({ searchQuery: "", searchResults: [], searchLoading: false });
    }
  },

  loadConversations: async () => {
    if (!hasTauri()) return;
    set({ conversationsLoading: true });
    try {
      const res = await invoke<ConversationsList>("agent_conversations_list", { limit: 50 });
      set({
        activeConversationId: res.activeId,
        conversations: res.conversations,
        conversationsLoading: false,
      });
    } catch {
      set({ conversationsLoading: false });
    }
  },

  searchConversations: async (query) => {
    const reqId = ++searchSeq;
    const trimmed = query.trim();
    set({ searchQuery: query });
    if (!trimmed) {
      set({ searchResults: [], searchLoading: false });
      return;
    }
    if (!hasTauri()) {
      const q = trimmed.toLowerCase();
      const hits: ConversationSearchHit[] = get()
        .conversations.filter((c) => c.title.toLowerCase().includes(q) || c.preview.toLowerCase().includes(q))
        .map((c) => {
          const source = c.preview.toLowerCase().includes(q) ? c.preview : c.title;
          const idx = source.toLowerCase().indexOf(q);
          const snippet =
            idx >= 0
              ? `${source.slice(0, idx)}\x1e${source.slice(idx, idx + trimmed.length)}\x1f${source.slice(idx + trimmed.length)}`
              : source;
          return {
            conversationId: c.id,
            title: c.title,
            snippet,
            updatedAt: c.updatedAt,
            matchCount: 1,
          };
        });
      set({ searchResults: hits, searchLoading: false });
      return;
    }
    set({ searchLoading: true });
    try {
      const hits = await invoke<ConversationSearchHit[]>("agent_conversations_search", {
        query: trimmed,
        limit: 30,
      });
      if (reqId === searchSeq) {
        set({ searchResults: hits, searchLoading: false });
      }
    } catch {
      if (reqId === searchSeq) {
        set({ searchResults: [], searchLoading: false });
      }
    }
  },

  switchConversation: async (id) => {
    if (get().activeTurn) return;
    if (!hasTauri()) {
      set({ activeConversationId: id, historyOpen: false, planSteps: [], planTurnId: null });
      return;
    }
    try {
      const history = await invoke<HistoryMessage[]>("agent_conversation_switch", { id });
      set({
        activeConversationId: id,
        items: historyToChatItems(history),
        planSteps: [],
        planTurnId: null,
        historyOpen: false,
        searchQuery: "",
        searchResults: [],
      });
    } catch (e) {
      set((s) => ({ items: [...s.items, { kind: "notice", id: uid(), tone: "error", text: errorMessage(e) }] }));
    }
  },

  renameConversation: async (id, title) => {
    const clean = title.trim();
    if (!clean) return;
    if (hasTauri()) {
      await invoke("agent_conversation_rename", { id, title: clean });
    }
    set((s) => ({
      conversations: s.conversations.map((c) => (c.id === id ? { ...c, title: clean } : c)),
      searchResults: s.searchResults.map((h) => (h.conversationId === id ? { ...h, title: clean } : h)),
    }));
  },

  deleteConversation: async (id) => {
    const isActive = get().activeConversationId === id;
    if (isActive && get().activeTurn) return;
    if (!hasTauri()) {
      set((s) => ({
        conversations: s.conversations.filter((c) => c.id !== id),
        searchResults: s.searchResults.filter((h) => h.conversationId !== id),
        ...(isActive ? { activeConversationId: uid(), items: [], planSteps: [], planTurnId: null } : {}),
      }));
      return;
    }
    const nextActiveId = await invoke<string | null>("agent_conversation_delete", { id });
    set((s) => ({
      conversations: s.conversations.filter((c) => c.id !== id),
      searchResults: s.searchResults.filter((h) => h.conversationId !== id),
      ...(nextActiveId ? { activeConversationId: nextActiveId, items: [], planSteps: [], planTurnId: null } : {}),
    }));
  },

  exportConversation: async (id) => {
    if (hasTauri()) {
      return await invoke<string>("agent_conversation_export", { id: id ?? null });
    }
    const s = get();
    const targetId = id ?? s.activeConversationId;
    const conv = s.conversations.find((c) => c.id === targetId);
    return formatItemsAsMarkdown(conv?.title ?? "Разговор с JARVIS", s.items);
  },

  send: async (text, attachments, displayText) => {
    if (get().activeTurn) return { ok: false, reason: "busy" };
    const cleanDisplay = displayText?.trim() || undefined;
    const visibleText = cleanDisplay ?? text;
    const area = useArea.getState().pending;
    if (!hasTauri()) {
      if (area) useArea.setState({ pending: null });
      const turnId = uid();
      set((s) => ({
        activeTurn: turnId,
        phase: "thinking",
        failedDraft: null,
        items: [...s.items, { kind: "user", id: uid(), text: visibleText, attachments, area }],
      }));
      window.setTimeout(() => {
        set((s) => ({
          activeTurn: null,
          phase: null,
          items: [
            ...s.items,
            {
              kind: "assistant",
              id: uid(),
              turnId,
              text: `Выполняю запрос: **${visibleText}**. Все исполнительные модули активны.`,
              streaming: false,
            },
          ],
        }));
        if (usePrefs.getState().autoSpeakReplies) {
          void workspaceIpc.tts.speak(`Выполняю запрос: ${visibleText}. Все исполнительные модули активны.`, {
            interrupt: true,
          });
        }
      }, 450);
      return { ok: true };
    }
    const optimisticId = uid();
    const turnId = crypto.randomUUID();
    sentTurnIds.add(turnId);
    turnPrompts.set(turnId, { text, attachments });
    if (area) useArea.setState({ pending: null });
    set((s) => ({
      activeTurn: turnId,
      phase: "thinking",
      failedDraft: null,
      items: [...s.items, { kind: "user", id: optimisticId, text: visibleText, attachments, area }],
    }));
    try {
      const payload = cleanDisplay
        ? { text, attachments, turnId, displayText: cleanDisplay }
        : { text, attachments, turnId };
      const res = await invoke<SendResult>("agent_send", payload);
      if (res && res.turnId !== turnId && !finishedTurns.includes(res.turnId)) {
        turnPrompts.set(res.turnId, { text, attachments });
      }
      if (res?.conversationId) {
        set({ activeConversationId: res.conversationId });
      }
      if (res && get().activeTurn === turnId && sentTurnIds.has(turnId) && !finishedTurns.includes(res.turnId)) {
        set({ activeTurn: res.turnId, phase: "thinking" });
      }
      return { ok: true };
    } catch (e) {
      sentTurnIds.delete(turnId);
      turnPrompts.delete(turnId);
      const errText = errorMessage(e);
      if (area && !useArea.getState().pending) {
        useArea.setState({ pending: area });
      }
      const providerError = isProviderSetupError(errText) || get().status?.configured === false;
      const errCode = isAppError(e) ? e.code : undefined;
      const resetAt =
        errCode === "jarvis_limit" &&
        isAppError(e) &&
        typeof e.retryAfterSecs === "number" &&
        Number.isFinite(e.retryAfterSecs) &&
        e.retryAfterSecs >= 0
          ? Date.now() + e.retryAfterSecs * 1000
          : undefined;
      set((s) => ({
        ...(s.activeTurn === turnId ? { activeTurn: null, phase: null, waitUntil: null } : {}),
        failedDraft: { id: uid(), text, attachments },
        items: [
          ...s.items.filter((it) => it.id !== optimisticId),
          {
            kind: "notice",
            id: uid(),
            tone: "error",
            text: errText,
            retry: area ? { text, attachments, area } : { text, attachments },
            providerError,
            ...(errCode ? { code: errCode } : {}),
            ...(resetAt !== undefined ? { resetAt } : {}),
          },
        ],
      }));
      return { ok: false, reason: "error", error: errText };
    }
  },

  retryNotice: async (noticeId) => {
    if (get().activeTurn) return false;
    const target = get().items.find(
      (it): it is Extract<ChatItem, { kind: "notice" }> => it.kind === "notice" && it.id === noticeId && !!it.retry,
    );
    if (!target?.retry) return false;
    const { text, attachments, area } = target.retry;
    set((s) => ({ items: s.items.filter((it) => it.id !== noticeId) }));
    if (area && !useArea.getState().pending) {
      useArea.setState({ pending: area });
    }
    const outcome = await get().send(text, attachments);
    if (outcome.ok && typeof window !== "undefined") {
      window.dispatchEvent(new CustomEvent("jarvis:retry-succeeded", { detail: { text, attachments } }));
    }
    return outcome.ok;
  },

  cancel: async () => {
    if (!hasTauri()) {
      set((s) => ({
        activeTurn: null,
        phase: null,
        planSteps: s.planSteps.map((st) => (st.status === "running" ? { ...st, status: "failed" } : st)),
      }));
      return;
    }
    try {
      await invoke("agent_cancel");
    } catch (e) {
      set((s) => ({ items: [...s.items, { kind: "notice", id: uid(), tone: "error", text: errorMessage(e) }] }));
    }
  },

  confirm: async (callId, approved) => {
    const prev = get().items.find(
      (it): it is Extract<ChatItem, { kind: "tool" }> => it.kind === "tool" && it.id === callId,
    );
    const prevStatus: ToolStatus = prev?.status ?? "awaiting";
    set((s) => {
      const items = s.items.map((it) =>
        it.kind === "tool" && it.id === callId
          ? { ...it, status: approved ? ("running" as const) : ("declined" as const) }
          : it,
      );
      return { items, ...deriveToolScalars(items, s.runningTool) };
    });
    if (!hasTauri()) {
      window.setTimeout(() => {
        set((s) => {
          const items = s.items.map((it) =>
            it.kind === "tool" && it.id === callId
              ? {
                  ...it,
                  status: approved ? ("ok" as const) : ("declined" as const),
                  summary: approved ? "Подтверждено и выполнено" : "Отклонено пользователем",
                }
              : it,
          );
          return { items, ...deriveToolScalars(items, s.runningTool) };
        });
      }, 300);
      return;
    }
    try {
      await invoke("agent_confirm", { callId, approved });
    } catch (e) {
      set((s) => ({
        items: [
          ...s.items.map((it) => (it.kind === "tool" && it.id === callId ? { ...it, status: prevStatus } : it)),
          {
            kind: "notice",
            id: uid(),
            tone: "error",
            text: `Не удалось отправить подтверждение: ${errorMessage(e)}`,
          },
        ],
      }));
    }
  },

  newConversation: async () => {
    if (get().activeTurn) return;
    if (hasTauri()) {
      try {
        await invoke("agent_new_conversation");
      } catch (e) {
        set((s) => ({
          items: [
            ...s.items,
            {
              kind: "notice",
              id: uid(),
              tone: "error",
              text: `Не удалось начать новый разговор: ${errorMessage(e)}`,
            },
          ],
        }));
        return;
      }
    }
    flushTextDelta();
    turnPrompts.clear();
    set({
      items: [],
      planSteps: [],
      planTurnId: null,
      runningTool: null,
      awaitingCount: 0,
      awaitingToolTitle: null,
      failedDraft: null,
      activeConversationId: null,
    });
    if (hasTauri()) {
      void get().loadConversations();
    }
  },

  clearPlan: () => set({ planSteps: [], planTurnId: null }),
  clearFailedDraft: () => set({ failedDraft: null }),
}));

/** Turns the voice pipeline speaks itself (never read aloud a second time). */
const voiceTurns = new Set<string>();
const sentTurnIds = new Set<string>();
const turnPrompts = new Map<string, RetryPayload>();
/** Unnamed voice phrases waiting for the model's verdict: their words join
 * the chat only once it answers them. */
const ambientTurns = new Map<string, string>();

/** The user's words of an ambient turn, once it turns out to be meant for JARVIS. */
function revealAmbient(turnId: string, items: ChatItem[]): ChatItem[] {
  const text = ambientTurns.get(turnId);
  if (text === undefined) return items;
  ambientTurns.delete(turnId);
  return [...items, { kind: "user", id: uid(), text, attachments: [] }];
}

/** Buffered streaming textDelta awaiting the next animation frame flush. */
let pendingDelta: { turnId: string; text: string } | null = null;
let deltaRafId: number | null = null;

/** Flush any buffered textDelta synchronously into the store. */
export function flushTextDelta() {
  if (deltaRafId !== null) {
    if (typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(deltaRafId);
    }
    deltaRafId = null;
  }
  if (!pendingDelta) return;
  const { turnId, text } = pendingDelta;
  pendingDelta = null;
  useAgent.setState((s) => {
    let items = s.items;
    const patch: Partial<AgentStore> = {};
    if (ambientTurns.has(turnId)) {
      items = revealAmbient(turnId, items);
      patch.activeTurn = turnId;
      patch.phase = "thinking";
      patch.planTurnId = turnId;
    }
    if (s.waitUntil) patch.waitUntil = null;
    const last = items[items.length - 1];
    if (last && last.kind === "assistant" && last.turnId === turnId && last.streaming) {
      const nextItems = items.slice(0, -1);
      nextItems.push({ ...last, text: last.text + text });
      patch.items = nextItems;
    } else {
      patch.items = [...items, { kind: "assistant", id: uid(), turnId, text, streaming: true }];
    }
    return patch;
  });
}

function scheduleDeltaFlush() {
  if (deltaRafId !== null) return;
  if (typeof requestAnimationFrame === "function") {
    deltaRafId = requestAnimationFrame(() => {
      deltaRafId = null;
      flushTextDelta();
    });
  } else {
    flushTextDelta();
  }
}

export function applyAgentEvent(ev: AgentEvent) {
  const set = useAgent.setState;
  switch (ev.type) {
    case "turnStarted":
      if (ev.voice) voiceTurns.add(ev.turnId);
      if (ev.ambient) {
        // Possibly the room's words: no bubble, no «thinking» until the model answers.
        ambientTurns.set(ev.turnId, ev.userText);
        break;
      }
      flushTextDelta();
      set((s) => {
        // Requests started outside the composer (CLI, voice) still appear in the chat.
        const known = sentTurnIds.delete(ev.turnId);
        if (!turnPrompts.has(ev.turnId) && ev.userText) {
          turnPrompts.set(ev.turnId, { text: ev.userText, attachments: [] });
        }
        return {
          activeTurn: ev.turnId,
          activeConversationId: ev.conversationId || s.activeConversationId,
          phase: "thinking",
          planSteps: s.planTurnId === ev.turnId ? s.planSteps : [],
          planTurnId: ev.turnId,
          items: known
            ? s.items
            : [...s.items, { kind: "user", id: uid(), text: ev.userText, attachments: [], area: ev.area ?? null }],
        };
      });
      break;
    case "phase":
      set({ phase: ev.phase, waitUntil: null });
      break;
    case "waiting":
      set({ waitUntil: Date.now() + ev.seconds * 1000 });
      break;
    case "plan_updated":
    case "planUpdated":
      set({
        planTurnId: ev.turnId,
        planSteps: (ev.steps ?? []).map((st, idx) => ({
          id: st.id || `step-${idx + 1}`,
          title: st.title,
          status: normalizeStepStatus(st.status),
        })),
      });
      break;
    case "textDelta":
      if (pendingDelta && pendingDelta.turnId !== ev.turnId) {
        flushTextDelta();
      }
      if (pendingDelta) {
        pendingDelta.text += ev.text;
      } else {
        pendingDelta = { turnId: ev.turnId, text: ev.text };
      }
      scheduleDeltaFlush();
      break;
    case "toolStarted":
      flushTextDelta();
      if (ambientTurns.has(ev.turnId)) {
        set((s) => ({ activeTurn: ev.turnId, planTurnId: ev.turnId, items: revealAmbient(ev.turnId, s.items) }));
      }
      set((s) => {
        // Close the current text segment so later text starts below the tool row.
        const items = s.items.map((it) =>
          it.kind === "assistant" && it.turnId === ev.turnId ? { ...it, streaming: false } : it,
        );
        const existing = items.find((it) => it.kind === "tool" && it.id === ev.callId);
        if (existing) {
          const nextItems = items.map((it) =>
            it.kind === "tool" && it.id === ev.callId ? { ...it, status: "running" as const } : it,
          );
          return { items: nextItems, ...deriveToolScalars(nextItems, s.runningTool) };
        }
        const nextItems: ChatItem[] = [
          ...items,
          {
            kind: "tool",
            id: ev.callId,
            turnId: ev.turnId,
            tool: ev.tool,
            title: ev.title,
            status: "running",
            args: ev.args,
          },
        ];
        return {
          phase: "acting",
          items: nextItems,
          ...deriveToolScalars(nextItems, s.runningTool),
        };
      });
      break;
    case "toolProgress":
      set((s) => ({
        items: s.items.map((it) =>
          it.kind === "tool" && it.id === ev.callId
            ? { ...it, progress: [...(it.progress ?? []), ev.line].slice(-4) }
            : it,
        ),
      }));
      break;
    case "confirmationRequired":
      flushTextDelta();
      set((s) => {
        const items = s.items.map((it) =>
          it.kind === "assistant" && it.turnId === ev.turnId ? { ...it, streaming: false } : it,
        );
        const nextItems: ChatItem[] = [
          ...items.filter((it) => !(it.kind === "tool" && it.id === ev.callId)),
          {
            kind: "tool",
            id: ev.callId,
            turnId: ev.turnId,
            tool: ev.tool,
            title: ev.title,
            status: "awaiting",
            args: null,
            risk: ev.risk,
            details: ev.details,
          },
        ];
        return {
          items: nextItems,
          ...deriveToolScalars(nextItems, s.runningTool),
        };
      });
      break;
    case "toolFinished":
      set((s) => {
        const items = s.items.map((it) =>
          it.kind === "tool" && it.id === ev.callId
            ? {
                ...it,
                status:
                  it.status === "declined" ? ("declined" as const) : ev.ok ? ("ok" as const) : ("failed" as const),
                summary: ev.summary,
                error: ev.error,
                card: ev.card ?? it.card,
                preview: ev.preview,
              }
            : ev.preview && it.kind === "tool" && it.preview
              ? { ...it, preview: undefined }
              : it,
        );
        return { items, ...deriveToolScalars(items, s.runningTool) };
      });
      break;
    case "report": {
      flushTextDelta();
      window.clearTimeout(flashTimer);
      const flash = ev.tone === "ok" ? "happy" : "error";
      set((s) => ({
        flash,
        items: [...s.items, { kind: "assistant", id: uid(), turnId: "", text: ev.text, streaming: false }],
      }));
      flashTimer = window.setTimeout(() => set({ flash: null }), 2200);
      break;
    }
    case "notice":
      flushTextDelta();
      set((s) => ({ items: [...s.items, { kind: "notice", id: uid(), tone: ev.tone, text: ev.text }] }));
      break;
    case "turnFinished":
    case "turn_done": {
      flushTextDelta();
      const status = ev.status ?? "completed";
      const errText = ev.error ?? null;
      const retry = turnPrompts.get(ev.turnId);
      turnPrompts.delete(ev.turnId);
      if (status === "ignored" || ambientTurns.has(ev.turnId)) {
        // Not meant for JARVIS, or over before a word of an answer: as if
        // never heard — no bubble, no notice.
        ambientTurns.delete(ev.turnId);
        voiceTurns.delete(ev.turnId);
        break;
      }
      finishedTurns.push(ev.turnId);
      if (finishedTurns.length > 20) finishedTurns.shift();
      window.clearTimeout(flashTimer);
      const flash = status === "completed" ? "happy" : status === "failed" ? "error" : null;

      const prevItems = useAgent.getState().items;
      const assistantReply = prevItems
        .filter(
          (it): it is Extract<ChatItem, { kind: "assistant" }> => it.kind === "assistant" && it.turnId === ev.turnId,
        )
        .map((it) => it.text.trim())
        .filter(Boolean)
        .join("\n\n");

      const errorCode = ev.errorCode;
      const resetAt =
        errorCode === "jarvis_limit" &&
        typeof ev.retryAfterSecs === "number" &&
        Number.isFinite(ev.retryAfterSecs) &&
        ev.retryAfterSecs >= 0
          ? Date.now() + ev.retryAfterSecs * 1000
          : undefined;

      set((s) => ({
        ...(s.activeTurn === ev.turnId ? { activeTurn: null, phase: null, waitUntil: null } : {}),
        flash,
        planSteps:
          s.planTurnId === ev.turnId
            ? status === "completed"
              ? s.planSteps.map((st) => (st.status === "running" ? { ...st, status: "done" } : st))
              : status === "failed" || status === "cancelled"
                ? s.planSteps.map((st) => (st.status === "running" ? { ...st, status: "failed" } : st))
                : s.planSteps
            : s.planSteps,
        items: [
          ...s.items.map((it) =>
            it.kind === "assistant" && it.turnId === ev.turnId ? { ...it, streaming: false } : it,
          ),
          ...(status === "failed" && errText
            ? [
                {
                  kind: "notice" as const,
                  id: uid(),
                  tone: "error" as const,
                  text: errText,
                  ...(retry ? { retry } : {}),
                  providerError: isProviderSetupError(errText) || s.status?.configured === false,
                  ...(errorCode ? { code: errorCode } : {}),
                  ...(resetAt !== undefined ? { resetAt } : {}),
                },
              ]
            : status === "cancelled"
              ? [{ kind: "notice" as const, id: uid(), tone: "info" as const, text: "Остановлено" }]
              : []),
        ],
      }));

      if (flash) flashTimer = window.setTimeout(() => set({ flash: null }), flash === "happy" ? 1600 : 2400);
      if (useAgent.getState().historyOpen) {
        void useAgent.getState().loadConversations();
      }

      // Auto-speak reply if enabled in preferences and not an active voice-mode turn
      if (status === "completed" && assistantReply && usePrefs.getState().autoSpeakReplies) {
        // A spoken turn is already said by the voice pipeline; reading it
        // again here was a second voice over the first.
        const vState = useVoice.getState().state;
        const isVoiceTurn = voiceTurns.has(ev.turnId) || (vState !== "idle" && vState !== "dormant");
        if (!isVoiceTurn) {
          const spoken = stripMarkdownForSpeech(assistantReply);
          if (spoken) {
            void invoke("tts_speak", { text: spoken, interrupt: true }).catch(() => {
              void workspaceIpc.tts.speak(spoken, { interrupt: true });
            });
          }
        }
      }
      break;
    }
  }
}

export async function startAgentFeed() {
  void ensureWorkspaceFeeds();
  if (hasTauri()) {
    await listen<AgentEvent>("agent:event", (e) => applyAgentEvent(e.payload));
    await listen("settings:changed", () => void useAgent.getState().loadStatus());
  }
  await useAgent.getState().loadStatus();
  await useAgent.getState().loadHistory();
  await useAgent.getState().loadConversations();
}

/** Eye mood implied by the agent's state, or null when idle. */
export function useAgentMood(): EyeMood | null {
  const active = useAgent((s) => s.activeTurn);
  const flash = useAgent((s) => s.flash);
  const awaiting = useAgent((s) => s.awaitingCount > 0);
  if (active && awaiting) return "attentive";
  if (active) return "thinking";
  if (flash) return flash;
  return null;
}
