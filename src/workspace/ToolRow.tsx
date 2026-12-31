import { useEffect, useMemo, useRef, useState } from "react";
import { CardView } from "../overlay/cards/CardView";
import { normalizeCard } from "../overlay/cards/normalize";
import { type ChatItem, useAgent } from "../store/agent";
import { Icon, type IconName } from "../ui/Icon";
import { WsIcon } from "./WorkspaceIcons";

type ToolItem = Extract<ChatItem, { kind: "tool" }>;

function iconFor(tool: string): IconName {
  if (tool === "explain_card" || tool === "explain_clear") return "cards";
  if (tool === "speak_aloud" || tool.startsWith("audio") || tool.startsWith("volume")) return "volume";
  if (tool.startsWith("brightness")) return "sun";
  if (tool.startsWith("media")) return "play";
  if (tool === "window_layout" || tool.startsWith("window") || tool.startsWith("app")) return "window";
  if (tool === "focus_session" || tool.startsWith("timer") || tool.startsWith("reminder")) return "timer";
  if (tool === "selection_grab" || tool.startsWith("clip")) return "clipboard";
  if (tool === "tasks_manage" || tool === "mission_plan") return "check";
  if (tool.startsWith("browser") || tool.startsWith("web") || tool === "open_url") return "globe";
  if (
    tool === "system_diagnostics" ||
    tool.startsWith("shell") ||
    tool.startsWith("dev") ||
    tool.startsWith("process")
  ) {
    return "terminal";
  }
  if (tool.startsWith("screen") || tool.startsWith("ui")) return "eye";
  if (tool.startsWith("file") || tool.startsWith("fs")) return "file";
  return "bolt";
}

/** Where he works rather than what he thinks: these stand on the thread with
 *  an icon of their own. */
function isPlace(tool: string): boolean {
  return /^(app_launch|open_target|open_url|window_action|window_layout|computer_do|screen_capture|browser)/.test(tool);
}

export function ToolRow({ item }: { item: ToolItem }) {
  const [open, setOpen] = useState(false);
  const confirm = useAgent((s) => s.confirm);
  const cardRef = useRef<HTMLDivElement>(null);
  const isAwaitingHigh = item.status === "awaiting" && item.risk === "high";

  useEffect(() => {
    if (isAwaitingHigh) {
      cardRef.current?.focus();
    }
  }, [isAwaitingHigh, item.id]);

  const inlineCard = useMemo(() => {
    if (item.status !== "ok") return null;
    if (item.tool !== "explain_card" && item.card === undefined) return null;
    return normalizeCard(item.card ?? item.args);
  }, [item.status, item.tool, item.card, item.args]);

  if (item.status === "awaiting") {
    const isHigh = item.risk === "high";
    return (
      <div
        ref={isHigh ? cardRef : undefined}
        tabIndex={isHigh ? -1 : undefined}
        className={`confirm-card risk-${item.risk ?? "moderate"}`}
        role="group"
        aria-label="Нужно подтверждение"
      >
        <div className="confirm-head">
          <span className="confirm-head-left">
            <Icon name={iconFor(item.tool)} size={15} />
            <span className="confirm-title">{item.title}</span>
          </span>
          <span className={`confirm-risk-pill${isHigh ? " is-high" : ""}`}>
            <WsIcon name="shield" size={11} />
            <span>{isHigh ? "Высокий риск" : "Требует разрешения"}</span>
          </span>
        </div>
        {item.details && <pre className="confirm-details">{item.details}</pre>}
        <div className="confirm-actions">
          <button type="button" className="btn btn-quiet" onClick={() => void confirm(item.id, false)}>
            Отклонить
          </button>
          <button
            type="button"
            className="btn btn-solid confirm-allow-btn"
            onClick={() => void confirm(item.id, true)}
            autoFocus={!isHigh}
          >
            <WsIcon name="check" size={13} />
            <span>Разрешить</span>
          </button>
        </div>
      </div>
    );
  }

  const hasDetails = (item.args !== null && item.args !== undefined) || !!item.summary || !!item.error;
  const place = isPlace(item.tool);
  return (
    <div className={`tool-row is-${item.status}${open ? " is-open" : ""}${place ? " is-place" : ""}`}>
      {place && (
        <span className="tool-place" aria-hidden="true">
          <Icon name={iconFor(item.tool)} size={11} />
        </span>
      )}
      <button
        type="button"
        className="tool-line"
        title={hasDetails ? "Подробности шага" : undefined}
        onClick={() => hasDetails && setOpen((o) => !o)}
        aria-expanded={open}
      >
        {item.status === "failed" && (
          <span className="tool-failed" role="img" aria-label="Не вышло">
            <Icon name="alert" size={13} />
          </span>
        )}
        <span className={`tool-title${item.status === "running" ? " is-shimmer" : ""}`}>{item.title}</span>
        {item.status === "failed" && <span className="tool-why">{item.error || item.summary}</span>}
      </button>
      {item.status === "running" && item.progress && item.progress.length > 0 && (
        <pre className="tool-progress">{item.progress.join("\n")}</pre>
      )}
      {open && hasDetails && (
        <div className="tool-details">
          {item.args !== null && item.args !== undefined && (
            <pre>{typeof item.args === "string" ? item.args : JSON.stringify(item.args, null, 2)}</pre>
          )}
          {(item.error || item.summary) && (
            <p className={item.error ? "tool-detail-error" : ""}>{item.error ?? item.summary}</p>
          )}
        </div>
      )}
      {inlineCard && (
        <div className="tool-inline-card">
          <CardView spec={inlineCard} compact />
        </div>
      )}
    </div>
  );
}
