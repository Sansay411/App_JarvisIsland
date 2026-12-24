import type { ReactNode } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import jarvisMarkUrl from "../../assets/jarvis-mark.svg";
import { isTauri } from "../lib/ipc";
import { Icon } from "./Icon";
import "./window-title-bar.css";

export interface WindowTitleBarProps {
  title: string;
  subtitle?: string;
  leading?: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
  className?: string;
  leftClassName?: string;
  onClose?: () => void;
}

function runWindowAction(fn: (w: ReturnType<typeof getCurrentWindow>) => Promise<void>) {
  if (isTauri()) void fn(getCurrentWindow());
}

export function WindowTitleBar({
  title,
  subtitle,
  leading,
  children,
  actions,
  className,
  leftClassName,
  onClose,
}: WindowTitleBarProps) {
  const handleClose = () => {
    if (onClose) {
      onClose();
      return;
    }
    runWindowAction((w) => w.close());
  };

  return (
    <header className={`wtb${className ? ` ${className}` : ""}`} data-tauri-drag-region>
      <div className={`wtb-left${leftClassName ? ` ${leftClassName}` : ""}`} data-tauri-drag-region>
        {leading}
        <div className="wtb-brand" data-tauri-drag-region>
          <img className="wtb-mark" src={jarvisMarkUrl} alt="" draggable={false} />
          <span className="wtb-title" data-tauri-drag-region>
            {title}
          </span>
          {subtitle && (
            <span className="wtb-subtitle" data-tauri-drag-region>
              {subtitle}
            </span>
          )}
        </div>
      </div>
      {children}
      <div className="wtb-spacer" data-tauri-drag-region />
      {actions && <div className="wtb-actions">{actions}</div>}
      <div className="wtb-win">
        <button
          type="button"
          className="wtb-win-btn"
          aria-label="Свернуть"
          onClick={() => runWindowAction((w) => w.minimize())}
        >
          <Icon name="minimize" size={16} />
        </button>
        <button
          type="button"
          className="wtb-win-btn"
          aria-label="Развернуть"
          onClick={() => runWindowAction((w) => w.toggleMaximize())}
        >
          <Icon name="maximize" size={14} />
        </button>
        <button
          type="button"
          className="wtb-win-btn is-close"
          aria-label="Закрыть"
          onClick={handleClose}
        >
          <Icon name="close" size={16} />
        </button>
      </div>
    </header>
  );
}
