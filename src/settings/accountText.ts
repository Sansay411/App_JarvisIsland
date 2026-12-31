/** Words for the «Аккаунты» cards. */

export interface AccountLimit {
  usedPercent: number;
  /** Unix seconds. */
  resetsAt?: number | null;
  windowMins?: number | null;
}

/** `ai::chatgpt::Account`. */
export interface CliAccount {
  installed: boolean;
  signedIn: boolean;
  email?: string | null;
  plan?: string | null;
  limits: AccountLimit[];
  error?: string | null;
}

/** `plus` → «План Plus». */
export function planLabel(plan?: string | null): string {
  if (!plan || plan === "unknown") return "";
  return `План ${plan[0]!.toUpperCase()}${plan.slice(1)}`;
}

/** «за 5 ч использовано 24%», «за неделю использовано 7%». */
export function limitText({ usedPercent, windowMins }: AccountLimit): string {
  const used = `использовано ${Math.round(usedPercent)}%`;
  if (!windowMins) return used;
  if (windowMins >= 7 * 1440 && windowMins < 8 * 1440) return `за неделю ${used}`;
  if (windowMins >= 1440) return `за ${Math.round(windowMins / 1440)} дн. ${used}`;
  return `за ${Math.max(1, Math.round(windowMins / 60))} ч ${used}`;
}
