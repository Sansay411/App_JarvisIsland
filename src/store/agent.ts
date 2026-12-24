// Conversation state for the workspace, fed by native agent events.

import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { errorMessage } from "../lib/ipc";
import type {
  AgentEvent,
  AgentPhase,
  AgentStatus,
  ConversationSearchHit,
  ConversationsList,
  ConversationSummary,
  HistoryMessage,
  PlanStep,
  PlanStepStatus,
  RiskLevel,
  SendResult,
} from "../lib/agent-types";
import { ensureWorkspaceFeeds, hasTauri, stripMarkdownForSpeech, workspaceIpc } from "../lib/workspace-ipc";
import type { EyeMood } from "../island/Eyes";
import { usePrefs } from "./prefs";
import { useVoice } from "./voice";
import { useArea } from "./area";
import type { PendingAreaPreview } from "../lib/agent-types";

export type { PlanStep, PlanStepStatus };
export type ToolStatus = "running" | "ok" | "failed" | "awaiting" | "declined";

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
    }
  | { kind: "notice"; id: string; tone: "error" | "info" | "warn"; text: string };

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
  send: (text: string, attachments: string[]) => Promise<void>;
  cancel: () => Promise<void>;
  confirm: (callId: string, approved: boolean) => Promise<void>;
  newConversation: () => Promise<void>;
  clearPlan: () => void;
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

export const useAgent = create<AgentStore>((set, get) => ({
  items: [],
  activeTurn: null,
  phase: null,
  status: null,
  flash: null,
  waitUntil: null,
  planSteps: [],
  planTurnId: null,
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
      set({ items: historyToChatItems(history) });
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
        .conversations.filter(
          (c) => c.title.toLowerCase().includes(q) || c.preview.toLowerCase().includes(q),
        )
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
      ...(nextActiveId
        ? { activeConversationId: nextActiveId, items: [], planSteps: [], planTurnId: null }
        : {}),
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

  send: async (text, attachments) => {
    if (get().activeTurn) return;
    const area = useArea.getState().pending;
    if (!hasTauri()) {
      if (area) useArea.setState({ pending: null });
      const turnId = uid();
      set((s) => ({
        activeTurn: turnId,
        phase: "thinking",
        items: [...s.items, { kind: "user", id: uid(), text, attachments, area }],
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
              text: `Выполняю запрос: **${text}**. Все исполнительные модули активны.`,
              streaming: false,
            },
          ],
        }));
        if (usePrefs.getState().autoSpeakReplies) {
          void workspaceIpc.tts.speak(`Выполняю запрос: ${text}. Все исполнительные модули активны.`, { interrupt: true });
        }
      }, 450);
      return;
    }
    const optimisticId = uid();
    const turnId = crypto.randomUUID();
    sentTurnIds.add(turnId);
    if (area) useArea.setState({ pending: null });
    set((s) => ({
      activeTurn: turnId,
      phase: "thinking",
      items: [...s.items, { kind: "user", id: optimisticId, text, attachments, area }],
    }));
    try {
      const res = await invoke<SendResult>("agent_send", { text, attachments, turnId });
      if (res?.conversationId) {
        set({ activeConversationId: res.conversationId });
      }
      if (res && get().activeTurn === turnId && sentTurnIds.has(turnId) && !finishedTurns.includes(res.turnId)) {
        set({ activeTurn: res.turnId, phase: "thinking" });
      }
    } catch (e) {
      sentTurnIds.delete(turnId);
      if (area && !useArea.getState().pending) {
        useArea.setState({ pending: area });
      }
      set((s) => ({
        ...(s.activeTurn === turnId ? { activeTurn: null, phase: null, waitUntil: null } : {}),
        items: [
          ...s.items.filter((it) => it.id !== optimisticId),
          { kind: "notice", id: uid(), tone: "error", text: errorMessage(e) },
        ],
      }));
    }
  },

  cancel: async () => {
    if (!hasTauri()) {
      set({ activeTurn: null, phase: null });
      return;
    }
    try {
      await invoke("agent_cancel");
    } catch (e) {
      set((s) => ({ items: [...s.items, { kind: "notice", id: uid(), tone: "error", text: errorMessage(e) }] }));
    }
  },

  confirm: async (callId, approved) => {
    set((s) => ({
      items: s.items.map((it) =>
        it.kind === "tool" && it.id === callId ? { ...it, status: approved ? "running" : "declined" } : it,
      ),
    }));
    if (!hasTauri()) {
      window.setTimeout(() => {
        set((s) => ({
          items: s.items.map((it) =>
            it.kind === "tool" && it.id === callId
              ? { ...it, status: approved ? "ok" : "declined", summary: approved ? "Подтверждено и выполнено" : "Отклонено пользователем" }
              : it,
          ),
        }));
      }, 300);
      return;
    }
    await invoke("agent_confirm", { callId, approved });
  },

  newConversation: async () => {
    if (get().activeTurn) return;
    if (hasTauri()) {
      await invoke("agent_new_conversation");
    }
    set({ items: [], planSteps: [], planTurnId: null, activeConversationId: null });
    if (hasTauri()) {
      void get().loadConversations();
    }
  },

  clearPlan: () => set({ planSteps: [], planTurnId: null }),
}));

/** Turns the voice pipeline speaks itself (never read aloud a second time). */
const voiceTurns = new Set<string>();
const sentTurnIds = new Set<string>();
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
      set((s) => {
        // Requests started outside the composer (CLI, voice) still appear in the chat.
        const known = sentTurnIds.delete(ev.turnId);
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
      if (ambientTurns.has(ev.turnId)) {
        set((s) => ({ activeTurn: ev.turnId, phase: "thinking", planTurnId: ev.turnId, items: revealAmbient(ev.turnId, s.items) }));
      }
      set((s) => {
        if (s.waitUntil) s = { ...s, waitUntil: null };
        const last = s.items[s.items.length - 1];
        if (last && last.kind === "assistant" && last.turnId === ev.turnId && last.streaming) {
          const items = s.items.slice(0, -1);
          items.push({ ...last, text: last.text + ev.text });
          return { items };
        }
        return { items: [...s.items, { kind: "assistant", id: uid(), turnId: ev.turnId, text: ev.text, streaming: true }] };
      });
      break;
    case "toolStarted":
      if (ambientTurns.has(ev.turnId)) {
        set((s) => ({ activeTurn: ev.turnId, planTurnId: ev.turnId, items: revealAmbient(ev.turnId, s.items) }));
      }
      set((s) => {
        // Close the current text segment so later text starts below the tool row.
        const items = s.items.map((it) => (it.kind === "assistant" && it.turnId === ev.turnId ? { ...it, streaming: false } : it));
        const existing = items.find((it) => it.kind === "tool" && it.id === ev.callId);
        if (existing) {
          return { items: items.map((it) => (it.kind === "tool" && it.id === ev.callId ? { ...it, status: "running" as const } : it)) };
        }
        return {
          phase: "acting",
          items: [...items, { kind: "tool", id: ev.callId, turnId: ev.turnId, tool: ev.tool, title: ev.title, status: "running", args: ev.args }],
        };
      });
      break;
    case "toolProgress":
      set((s) => ({
        items: s.items.map((it) =>
          it.kind === "tool" && it.id === ev.callId ? { ...it, progress: [...(it.progress ?? []), ev.line].slice(-4) } : it,
        ),
      }));
      break;
    case "confirmationRequired":
      set((s) => {
        const items = s.items.map((it) => (it.kind === "assistant" && it.turnId === ev.turnId ? { ...it, streaming: false } : it));
        return {
          items: [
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
          ],
        };
      });
      break;
    case "toolFinished":
      set((s) => ({
        items: s.items.map((it) =>
          it.kind === "tool" && it.id === ev.callId
            ? {
                ...it,
                status: it.status === "declined" ? "declined" : ev.ok ? "ok" : "failed",
                summary: ev.summary,
                error: ev.error,
                card: ev.card ?? it.card,
              }
            : it,
        ),
      }));
      break;
    case "report": {
      window.clearTimeout(flashTimer);
      const flash = ev.tone === "ok" ? "happy" : "error";
      set((s) => ({ flash, items: [...s.items, { kind: "assistant", id: uid(), turnId: "", text: ev.text, streaming: false }] }));
      flashTimer = window.setTimeout(() => set({ flash: null }), 2200);
      break;
    }
    case "notice":
      set((s) => ({ items: [...s.items, { kind: "notice", id: uid(), tone: ev.tone, text: ev.text }] }));
      break;
    case "turnFinished":
    case "turn_done": {
      const status = ev.status ?? "completed";
      const errText = ev.error ?? null;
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
        .filter((it): it is Extract<ChatItem, { kind: "assistant" }> => it.kind === "assistant" && it.turnId === ev.turnId)
        .map((it) => it.text.trim())
        .filter(Boolean)
        .join("\n\n");

      set((s) => ({
        ...(s.activeTurn === ev.turnId ? { activeTurn: null, phase: null, waitUntil: null } : {}),
        flash,
        planSteps:
          s.planTurnId === ev.turnId && status === "completed"
            ? s.planSteps.map((st) => (st.status === "running" ? { ...st, status: "done" } : st))
            : s.planSteps,
        items: [
          ...s.items.map((it) => (it.kind === "assistant" && it.turnId === ev.turnId ? { ...it, streaming: false } : it)),
          ...(status === "failed" && errText
            ? [{ kind: "notice" as const, id: uid(), tone: "error" as const, text: errText }]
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
  const awaiting = useAgent((s) => s.items.some((it) => it.kind === "tool" && it.status === "awaiting"));
  if (active && awaiting) return "attentive";
  if (active) return "thinking";
  if (flash) return flash;
  return null;
}
