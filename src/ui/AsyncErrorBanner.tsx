import { Icon } from "./Icon";
import "./async-error.css";

export interface AsyncErrorBannerProps {
  title?: string;
  detail?: string | null;
  onRetry?: () => void;
  retryLabel?: string;
  compact?: boolean;
  className?: string;
}

/** Strips multi-line stack traces and caps length so UI copy stays readable. */
export function sanitizeErrorDetail(detail?: string | null): string | null {
  if (!detail) return null;
  const firstLine = detail
    .split(/\r?\n/)
    .map((line) => line.trim())
    .find((line) => line.length > 0 && !line.startsWith("at "));
  if (!firstLine) return null;
  return firstLine.length > 180 ? `${firstLine.slice(0, 177)}…` : firstLine;
}

export function AsyncErrorBanner({
  title = "Не удалось загрузить данные",
  detail,
  onRetry,
  retryLabel = "Повторить",
  compact = false,
  className,
}: AsyncErrorBannerProps) {
  const safeDetail = sanitizeErrorDetail(detail);

  return (
    <div
      className={`async-error${compact ? " is-compact" : ""}${className ? ` ${className}` : ""}`}
      role="alert"
    >
      <div className="async-error-body">
        <span className="async-error-icon" aria-hidden="true">
          <Icon name="alert" size={16} />
        </span>
        <div className="async-error-copy">
          <strong className="async-error-title">{title}</strong>
          {safeDetail && <span className="async-error-detail">{safeDetail}</span>}
        </div>
      </div>
      {onRetry && (
        <button type="button" className="async-error-retry" onClick={onRetry}>
          <Icon name="restart" size={14} />
          <span>{retryLabel}</span>
        </button>
      )}
    </div>
  );
}
