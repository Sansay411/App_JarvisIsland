// Agent protocol mirrored from src-tauri/src/agent/events.rs.

export type AgentPhase = "thinking" | "acting" | "verifying";
export type RiskLevel = "low" | "moderate" | "high";
export type PlanStepStatus = "pending" | "running" | "done" | "failed";

export interface PlanStep {
  id: string;
  title: string;
  status: PlanStepStatus;
}

export interface PendingAreaPreview {
  id: string;
  width: number;
  height: number;
  screenRect: { x: number; y: number; width: number; height: number };
  thumbDataUrl: string;
  source: "picker" | "window" | "circle";
  windowTitle: string | null;
}

export type AgentEvent =
  /** `ambient`: a voice phrase heard without the name — shown only once the
   * model answers it; it may finish as `ignored` (not meant for JARVIS). */
  | {
      type: "turnStarted";
      turnId: string;
      conversationId: string;
      userText: string;
      voice?: boolean;
      ambient?: boolean;
      area?: PendingAreaPreview | null;
    }
  | { type: "phase"; turnId: string; phase: AgentPhase }
  | { type: "textDelta"; turnId: string; text: string }
  | { type: "toolStarted"; turnId: string; callId: string; tool: string; title: string; args: unknown }
  | { type: "toolProgress"; turnId: string; callId: string; line: string }
  | {
      type: "toolFinished";
      turnId: string;
      callId: string;
      ok: boolean;
      summary: string;
      error: string | null;
      card?: unknown;
      /** The screen after the step, data URL. */
      preview?: string;
    }
  | {
      type: "confirmationRequired";
      turnId: string;
      callId: string;
      tool: string;
      title: string;
      risk: RiskLevel;
      details: string;
    }
  | { type: "plan_updated"; turnId: string; steps: PlanStep[] }
  | { type: "planUpdated"; turnId: string; steps: PlanStep[] }
  | {
      type: "turnFinished";
      turnId: string;
      status: "completed" | "cancelled" | "failed" | "ignored";
      error: string | null;
      errorCode?: string;
      retryAfterSecs?: number;
    }
  | {
      type: "turn_done";
      turnId: string;
      status?: "completed" | "cancelled" | "failed" | "ignored";
      error?: string | null;
      errorCode?: string;
      retryAfterSecs?: number;
    }
  | { type: "report"; text: string; tone: "ok" | "error" }
  | { type: "notice"; text: string; tone: "warn" | "info" | "error" }
  | { type: "waiting"; turnId: string; seconds: number };

export interface AgentStatus {
  configured: boolean;
  provider: string;
  model: string;
  problem: string | null;
}

export interface SendResult {
  turnId: string;
  conversationId: string;
}

export interface HistoryMessage {
  role: "user" | "assistant" | "tool";
  text: string;
  toolTitle: string | null;
  toolOk: boolean | null;
  card?: unknown;
  createdAt: string;
}

export interface ConversationSummary {
  id: string;
  title: string;
  preview: string;
  messageCount: number;
  createdAt: string;
  updatedAt: string;
}

export interface ConversationSearchHit {
  conversationId: string;
  title: string;
  snippet: string;
  updatedAt: string;
  matchCount: number;
}

export interface ConversationsList {
  activeId: string;
  conversations: ConversationSummary[];
}
