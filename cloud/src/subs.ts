// Subscriptions of Jarvis Cloud. A payment gives an access code, the code
// opens the cloud on up to DEVICES computers until the paid time is over.
import { hmac } from "./core";

/** One more computer pushes out the one connected longest ago. */
export const DEVICES = 3;
// Crockford's base 32: no letters that look like digits.
const ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const LETTERS = 20;

export interface Plan {
  id: string;
  until: number;
}
/** `active`: how many subscriptions are paid for now. */
export type LivePlan = Plan & { active: number };

/** «jv-abcde…» the way people type it: any case, spaces, O for 0. Null when it cannot be a code. */
export function cleanCode(typed: string): string | null {
  const code = typed
    .toUpperCase()
    .replace(/[^0-9A-Z]/g, "")
    .replace(/^JV/, "")
    .replace(/O/g, "0")
    .replace(/[IL]/g, "1");
  return code.length === LETTERS && [...code].every((c) => ALPHABET.includes(c)) ? code : null;
}

async function idOf(code: string): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(code));
  return [...new Uint8Array(hash)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

/** The code of a payer is always the same, so it can be shown again without being stored. */
async function codeOf(secret: string, source: string): Promise<string> {
  const bytes = new Uint8Array(await hmac(secret, `subscription:${source}`));
  return Array.from({ length: LETTERS }, (_, i) => ALPHABET[(bytes[i] ?? 0) % 32]).join("");
}

/** Sets how long a payer's subscription lasts and returns their code. Safe to repeat. */
export async function grant(
  db: D1Database,
  secret: string,
  source: string,
  until: number,
  now: number,
): Promise<string> {
  if (!/^(telegram|gift):[\w-]{1,64}$/.test(source) || !Number.isSafeInteger(until)) throw new Error("bad grant");
  const code = await codeOf(secret, source);
  await db
    .prepare(
      `INSERT INTO subs (id, source, until, created_at) VALUES (?, ?, ?, ?)
       ON CONFLICT (source) DO UPDATE SET until = excluded.until`,
    )
    .bind(await idOf(code), source, until, now)
    .run();
  return `JV-${code.match(/.{5}/g)?.join("-")}`;
}

export async function planOf(db: D1Database, device: string, now: number): Promise<LivePlan | null> {
  const { results } = await db
    .prepare(
      `SELECT s.id, s.until, (SELECT COUNT(*) FROM subs WHERE until > ?2) AS active
       FROM sub_devices d JOIN subs s ON s.id = d.sub WHERE d.device = ?1 AND s.until > ?2`,
    )
    .bind(device, now)
    .all<LivePlan>();
  return results[0] ?? null;
}

/** Opens the cloud on this computer. «unknown» and «ended» are told apart: only the first is a typo. */
export async function activate(
  db: D1Database,
  device: string,
  typed: string,
  now: number,
): Promise<Plan | "unknown" | "ended"> {
  const code = cleanCode(typed);
  if (!code) return "unknown";
  const { results } = await db
    .prepare("SELECT id, until FROM subs WHERE id = ?")
    .bind(await idOf(code))
    .all<Plan>();
  const plan = results[0];
  if (!plan) return "unknown";
  if (plan.until <= now) return "ended";
  await db.batch([
    db
      .prepare(
        `INSERT INTO sub_devices (device, sub, at) VALUES (?, ?, ?)
         ON CONFLICT (device) DO UPDATE SET sub = excluded.sub, at = excluded.at`,
      )
      .bind(device, plan.id, now),
    db
      .prepare(
        `DELETE FROM sub_devices WHERE sub = ?1 AND device NOT IN
           (SELECT device FROM sub_devices WHERE sub = ?1 ORDER BY at DESC, device = ?2 DESC LIMIT ?3)`,
      )
      .bind(plan.id, device, DEVICES),
  ]);
  return plan;
}

/** Dollars left on our DeepSeek account; 0 when it turns requests away. Throws when it can't be learned. */
export async function balance(key: string): Promise<number> {
  const res = await fetch("https://api.deepseek.com/user/balance", {
    headers: { authorization: `Bearer ${key}` },
    signal: AbortSignal.timeout(4000),
  });
  if (res.status === 401 || res.status === 402) return 0;
  if (!res.ok) throw new Error(`balance: ${res.status}`);
  const b = (await res.json()) as {
    is_available?: boolean;
    balance_infos?: { currency?: string; total_balance?: string }[];
  };
  if (!b.is_available) return 0;
  // An account is kept in dollars or in yuan.
  return (b.balance_infos ?? []).reduce(
    (sum, x) => sum + (Number(x.total_balance) || 0) / (x.currency === "CNY" ? 7.2 : 1),
    0,
  );
}
