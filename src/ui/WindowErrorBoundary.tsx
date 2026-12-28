import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { Component, type ErrorInfo, type ReactNode } from "react";
import { isTauri } from "../lib/ipc";
import { Icon } from "./Icon";
import "./window-error-boundary.css";

export type WindowKind = "areapick" | "overlay" | "reset" | "planner" | "welcome" | "settings" | "island";
export type ErrorBoundaryVariant = "standard" | "compact";

export interface WindowErrorBoundaryProps {
  windowLabel: WindowKind | string;
  variant?: ErrorBoundaryVariant;
  onReload?: () => void;
  onClose?: () => void;
  children: ReactNode;
}

interface WindowErrorBoundaryState {
  hasError: boolean;
  error: Error | null;
}

const COMPACT_WINDOWS = new Set<string>(["island", "overlay", "areapick"]);

export function defaultVariantForWindow(windowLabel: string): ErrorBoundaryVariant {
  return COMPACT_WINDOWS.has(windowLabel) ? "compact" : "standard";
}

export class WindowErrorBoundary extends Component<WindowErrorBoundaryProps, WindowErrorBoundaryState> {
  state: WindowErrorBoundaryState = { hasError: false, error: null };

  static getDerivedStateFromError(error: Error): WindowErrorBoundaryState {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error(`[WindowErrorBoundary:${this.props.windowLabel}]`, error, info.componentStack);
  }

  handleReload = (): void => {
    if (this.props.onReload) {
      this.props.onReload();
      this.setState({ hasError: false, error: null });
      return;
    }
    if (typeof window !== "undefined") {
      window.location.reload();
    }
  };

  handleClose = (): void => {
    if (this.props.onClose) {
      this.props.onClose();
      return;
    }
    if (isTauri()) {
      void getCurrentWebviewWindow()
        .close()
        .catch(() => {});
      return;
    }
    if (typeof window !== "undefined") {
      window.close();
    }
  };

  render(): ReactNode {
    if (!this.state.hasError) {
      return this.props.children;
    }

    const variant = this.props.variant ?? defaultVariantForWindow(this.props.windowLabel);

    if (variant === "compact") {
      return (
        <div className="win-err-compact" role="alert" data-window={this.props.windowLabel}>
          <div className="win-err-pill" data-overlay-interactive="">
            <span className="win-err-pill-icon" aria-hidden="true">
              <Icon name="alert" size={14} />
            </span>
            <span>Ошибка отображения</span>
            <button type="button" className="win-err-pill-btn is-primary" onClick={this.handleReload}>
              <Icon name="restart" size={12} />
              Обновить
            </button>
            <button type="button" className="win-err-pill-btn" onClick={this.handleClose} aria-label="Закрыть окно">
              <Icon name="close" size={12} />
            </button>
          </div>
        </div>
      );
    }

    return (
      <div className="win-err-standard" role="alert" data-window={this.props.windowLabel}>
        <div className="win-err-card">
          <div className="win-err-head">
            <span className="win-err-icon" aria-hidden="true">
              <Icon name="alert" size={18} />
            </span>
            <h1 className="win-err-title">Что-то пошло не так</h1>
          </div>
          <p className="win-err-desc">
            В этом окне произошла ошибка. Можно перезагрузить его или закрыть — остальное приложение продолжит работать.
          </p>
          <div className="win-err-actions">
            <button type="button" className="btn btn-solid" onClick={this.handleReload}>
              Перезагрузить
            </button>
            <button type="button" className="btn btn-quiet" onClick={this.handleClose}>
              Закрыть
            </button>
          </div>
        </div>
      </div>
    );
  }
}
