// Types and pure formatting/status helpers for the Jarvis Cloud quota card
// in Settings -> «Модель».

export interface QuotaCounter {
  used: number;
  limit: number;
}

export interface CloudStatus {
  day: string;
  resetsIn: number;
  /** Null without a subscription. */
  plan: { until: number; devices: number } | null;
  chat: QuotaCounter;
}

export type QuotaSeverity = "ok" | "warn" | "bad";

export function usageRatio(counter: QuotaCounter): number {
  const used = Math.max(0, Number.isFinite(counter.used) ? counter.used : 0);
  const limit = Number.isFinite(counter.limit) ? counter.limit : 0;
  if (limit <= 0) return used > 0 ? 1 : 0;
  return used / limit;
}

export function usagePercent(counter: QuotaCounter): number {
  return Math.min(100, Math.max(0, Math.round(usageRatio(counter) * 100)));
}

export function counterSeverity(counter: QuotaCounter): QuotaSeverity {
  const ratio = usageRatio(counter);
  if (ratio >= 1) return "bad";
  if (ratio >= 0.8) return "warn";
  return "ok";
}

export function overallSeverity(status: CloudStatus): QuotaSeverity {
  return counterSeverity(status.chat);
}

export function needsUpgradeHint(status: CloudStatus): boolean {
  return overallSeverity(status) !== "ok";
}

export function remainingResetSeconds(resetsIn: number, fetchedAtMs: number, nowMs = Date.now()): number {
  const safeResetsIn = Math.max(0, Number.isFinite(resetsIn) ? resetsIn : 0);
  const resetAtMs = fetchedAtMs + safeResetsIn * 1000;
  return Math.max(0, Math.ceil((resetAtMs - nowMs) / 1000));
}

export function formatResetCountdown(seconds: number): string {
  const safe = Math.max(0, Number.isFinite(seconds) ? Math.floor(seconds) : 0);
  if (safe < 60) return "менее минуты";
  const totalMinutes = Math.ceil(safe / 60);
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours > 0 && minutes > 0) return `${hours} ч ${minutes} мин`;
  if (hours > 0) return `${hours} ч`;
  return `${minutes} мин`;
}

export function formatLocalResetTime(resetsIn: number, fetchedAtMs = Date.now(), timeZone?: string): string {
  const safeResetsIn = Math.max(0, Number.isFinite(resetsIn) ? resetsIn : 0);
  const resetDate = new Date(fetchedAtMs + safeResetsIn * 1000);
  return new Intl.DateTimeFormat("ru-RU", {
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
    ...(timeZone ? { timeZone } : {}),
  }).format(resetDate);
}

export function formatCountUsage(counter: QuotaCounter): string {
  const used = Math.max(0, Number.isFinite(counter.used) ? Math.round(counter.used) : 0);
  const limit = Math.max(0, Number.isFinite(counter.limit) ? Math.round(counter.limit) : 0);
  return `${used} / ${limit}`;
}

/** «Оплачено до 2 февраля, до 3 компьютеров». */
export function planLine(plan: NonNullable<CloudStatus["plan"]>, timeZone?: string): string {
  const day = new Intl.DateTimeFormat("ru-RU", { day: "numeric", month: "long", timeZone }).format(plan.until);
  return `Оплачено до ${day}, до ${plan.devices} компьютеров`;
}

export function sanitizeCloudStatusError(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) {
    return "Не удалось узнать о подписке Jarvis Cloud. Проверьте подключение и повторите попытку.";
  }
  const hasSensitiveOrInternal =
    /\bj1\.[A-Za-z0-9._-]+/.test(trimmed) ||
    /https?:\/\//i.test(trimmed) ||
    /\n\s*at\s+/.test(trimmed) ||
    /panicked at|stack backtrace/i.test(trimmed);
  if (hasSensitiveOrInternal) {
    return "Не удалось узнать о подписке Jarvis Cloud. Проверьте подключение и повторите попытку.";
  }
  if (/^[А-Яа-яЁё]/.test(trimmed) && trimmed.length <= 180) {
    return trimmed;
  }
  return "Jarvis Cloud сейчас недоступен. Проверьте подключение к интернету и попробуйте снова.";
}
