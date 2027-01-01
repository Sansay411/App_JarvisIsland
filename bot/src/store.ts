// Everything the bot remembers, in one D1 database.
import type { TgUser } from "./telegram";
import type { Attachment, FileKind, Lang } from "./ui";

export interface User {
  id: number;
  name: string;
  username: string | null;
  lang: Lang;
  os: "win" | "mac" | null;
  screen_id: number | null;
  mode: string;
  rev: number;
  subscribed: number;
  blocked: number;
  talk: string;
  joined_at: number;
  seen_at: number;
}
export type Kind = "bug" | "idea" | "question" | "love";
export interface Ticket {
  id: number;
  user_id: number;
  kind: Kind;
  os: string | null;
  status: "open" | "answered" | "closed";
  helped: number | null;
  unread: number;
  created_at: number;
  updated_at: number;
}
export interface Post {
  id: number;
  ticket_id: number | null;
  user_id: number;
  owner: number;
  text: string;
  file_kind: FileKind | null;
  file_id: string | null;
  at: number;
}
export interface Cast {
  id: number;
  /** `club` goes to those who have paid. */
  kind: "release" | "text" | "club";
  body: string;
  after_id: number;
  sent: number;
  failed: number;
}
export interface Turn {
  q: string;
  a: string;
}

export const DRAFT_MAX = 20;
const day = (now = Date.now()) => new Date(now).toISOString().slice(0, 10);

export class Store {
  constructor(private readonly db: D1Database) {}

  // ------------------------------------------------------------- people
  /** Registers every action: creates the person, refreshes the name, bumps `rev`. */
  async touch(from: TgUser): Promise<User & { fresh: boolean }> {
    const now = Date.now();
    const lang: Lang = /^(ru|uk|be|kk|ky|uz|tg|hy|az)/.test(from.language_code ?? "ru") ? "ru" : "en";
    const name = [from.first_name, from.last_name].filter(Boolean).join(" ").slice(0, 80);
    const row = await this.db
      .prepare(
        `INSERT INTO users (id, name, username, lang, joined_at, seen_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)
         ON CONFLICT (id) DO UPDATE SET name = ?2, username = ?3, seen_at = ?5, blocked = 0, rev = rev + 1
         RETURNING *`,
      )
      .bind(from.id, name, from.username ?? null, lang, now)
      .first<User>();
    if (!row) throw new Error("user was not saved");
    return { ...row, fresh: row.rev === 0 };
  }

  user(id: number): Promise<User | null> {
    return this.db.prepare("SELECT * FROM users WHERE id = ?").bind(id).first<User>();
  }

  async patch(
    id: number,
    values: Partial<Pick<User, "lang" | "os" | "screen_id" | "mode" | "subscribed" | "blocked" | "talk">>,
  ) {
    const keys = Object.keys(values) as (keyof typeof values)[];
    if (!keys.length) return;
    await this.db
      .prepare(`UPDATE users SET ${keys.map((k) => `${k} = ?`).join(", ")} WHERE id = ?`)
      .bind(...keys.map((k) => values[k] ?? null), id)
      .run();
  }

  /** Remembers the new screen and returns the one it replaces. */
  async swapScreen(id: number, screenId: number, mode: string): Promise<number | null> {
    const [before] = await this.db.batch<{ screen_id: number | null }>([
      this.db.prepare("SELECT screen_id FROM users WHERE id = ?").bind(id),
      this.db.prepare("UPDATE users SET screen_id = ?, mode = ? WHERE id = ?").bind(screenId, mode, id),
    ]);
    return before?.results[0]?.screen_id ?? null;
  }

  async rev(id: number): Promise<number> {
    return (await this.db.prepare("SELECT rev FROM users WHERE id = ?").bind(id).first<number>("rev")) ?? -1;
  }

  async erase(id: number): Promise<void> {
    await this.db.batch([
      this.db
        .prepare("DELETE FROM posts WHERE user_id = ?1 OR ticket_id IN (SELECT id FROM tickets WHERE user_id = ?1)")
        .bind(id),
      this.db.prepare("DELETE FROM tickets WHERE user_id = ?").bind(id),
      this.db.prepare("DELETE FROM usage WHERE subject = ?").bind(String(id)),
      this.db.prepare("DELETE FROM pro_wait WHERE user_id = ?").bind(id),
      this.db.prepare("DELETE FROM users WHERE id = ?").bind(id),
    ]);
  }

  // ------------------------------------------------------------ letters
  async addDraft(userId: number, text: string, file?: Attachment): Promise<boolean> {
    const done = await this.db
      .prepare(
        `INSERT INTO posts (user_id, text, file_kind, file_id, at)
         SELECT ?1, ?2, ?3, ?4, ?5 WHERE (SELECT COUNT(*) FROM posts WHERE user_id = ?1 AND ticket_id IS NULL) < ?6`,
      )
      .bind(userId, text, file?.kind ?? null, file?.id ?? null, Date.now(), DRAFT_MAX)
      .run();
    return done.meta.changes > 0;
  }

  async draft(userId: number): Promise<Post[]> {
    const { results } = await this.db
      .prepare("SELECT * FROM posts WHERE user_id = ? AND ticket_id IS NULL ORDER BY id")
      .bind(userId)
      .all<Post>();
    return results;
  }

  async clearDraft(userId: number): Promise<void> {
    await this.db.prepare("DELETE FROM posts WHERE user_id = ? AND ticket_id IS NULL").bind(userId).run();
  }

  /** Turns the draft into a ticket. Null when there is nothing to send (a double tap). */
  async submit(userId: number, kind: Kind, os: string | null): Promise<number | null> {
    const now = Date.now();
    const id = await this.db
      .prepare(
        `INSERT INTO tickets (user_id, kind, os, created_at, updated_at)
         SELECT ?1, ?2, ?3, ?4, ?4 WHERE EXISTS (SELECT 1 FROM posts WHERE user_id = ?1 AND ticket_id IS NULL)
         RETURNING id`,
      )
      .bind(userId, kind, os, now)
      .first<number>("id");
    if (id === null) return null;
    const moved = await this.db
      .prepare("UPDATE posts SET ticket_id = ? WHERE user_id = ? AND ticket_id IS NULL")
      .bind(id, userId)
      .run();
    if (moved.meta.changes) return id;
    await this.db.prepare("DELETE FROM tickets WHERE id = ?").bind(id).run();
    return null;
  }

  ticket(id: number): Promise<Ticket | null> {
    return this.db.prepare("SELECT * FROM tickets WHERE id = ?").bind(id).first<Ticket>();
  }

  async thread(ticketId: number, limit = 12): Promise<Post[]> {
    const { results } = await this.db
      .prepare("SELECT * FROM posts WHERE ticket_id = ? ORDER BY id DESC LIMIT ?")
      .bind(ticketId, limit)
      .all<Post>();
    return results.reverse();
  }

  async say(ticket: Ticket, author: number, owner: boolean, text: string, file?: Attachment): Promise<void> {
    const now = Date.now();
    await this.db.batch([
      this.db
        .prepare(
          "INSERT INTO posts (ticket_id, user_id, owner, text, file_kind, file_id, at) VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(ticket.id, author, owner ? 1 : 0, text, file?.kind ?? null, file?.id ?? null, now),
      this.db
        .prepare("UPDATE tickets SET status = ?, unread = ?, helped = NULL, updated_at = ? WHERE id = ?")
        .bind(owner ? "answered" : "open", owner ? 1 : 0, now, ticket.id),
    ]);
  }

  async setTicket(id: number, values: Partial<Pick<Ticket, "status" | "helped" | "unread">>): Promise<void> {
    const keys = Object.keys(values) as (keyof typeof values)[];
    await this.db
      .prepare(`UPDATE tickets SET ${keys.map((k) => `${k} = ?`).join(", ")} WHERE id = ?`)
      .bind(...keys.map((k) => values[k] ?? null), id)
      .run();
  }

  async ticketsOf(userId: number): Promise<Ticket[]> {
    const { results } = await this.db
      .prepare("SELECT * FROM tickets WHERE user_id = ? ORDER BY unread DESC, updated_at DESC LIMIT 8")
      .bind(userId)
      .all<Ticket>();
    return results;
  }

  /** Subscribers of Jarvis Cloud first, then those who wait longest. */
  async inbox(): Promise<(Ticket & { name: string; text: string; paid: number })[]> {
    const { results } = await this.db
      .prepare(
        `SELECT t.*, u.name, EXISTS (SELECT 1 FROM payments WHERE user_id = t.user_id AND refunded = 0 AND until > ?) AS paid, (SELECT text FROM posts WHERE ticket_id = t.id AND owner = 0 AND text <> '' ORDER BY id DESC LIMIT 1) AS text
         FROM tickets t LEFT JOIN users u ON u.id = t.user_id WHERE t.status = 'open' ORDER BY paid DESC, t.updated_at LIMIT 10`,
      )
      .bind(Date.now())
      .all<Ticket & { name: string; text: string; paid: number }>();
    return results;
  }

  // ------------------------------------------------------- small things
  async get(key: string): Promise<string | null> {
    return this.db.prepare("SELECT value FROM kv WHERE key = ?").bind(key).first<string>("value");
  }
  async set(key: string, value: string): Promise<void> {
    await this.db
      .prepare("INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2")
      .bind(key, value)
      .run();
  }
  /** True only for the first caller. */
  async claim(key: string, value: string): Promise<boolean> {
    const done = await this.db
      .prepare("INSERT INTO kv (key, value) VALUES (?, ?) ON CONFLICT (key) DO NOTHING")
      .bind(key, value)
      .run();
    return done.meta.changes > 0;
  }

  async media(): Promise<Record<string, string>> {
    const { results } = await this.db
      .prepare("SELECT name, file_id FROM media")
      .all<{ name: string; file_id: string }>();
    return Object.fromEntries(results.map((r) => [r.name, r.file_id]));
  }
  async saveMedia(name: string, fileId: string): Promise<void> {
    await this.db
      .prepare("INSERT INTO media (name, file_id) VALUES (?1, ?2) ON CONFLICT (name) DO UPDATE SET file_id = ?2")
      .bind(name, fileId)
      .run();
  }
  async dropMedia(name: string): Promise<void> {
    await this.db.prepare("DELETE FROM media WHERE name = ?").bind(name).run();
  }

  /** Counts one use and says whether it still fits every limit. */
  async spend(kind: string, limits: [subject: string, max: number][]): Promise<boolean> {
    const today = day();
    // In order: someone over their own limit must not eat into everybody's.
    for (const [subject, max] of limits) {
      const row = await this.db
        .prepare(
          `INSERT INTO usage (day, subject, kind, amount) VALUES (?, ?, ?, 1)
           ON CONFLICT (day, subject, kind) DO UPDATE SET amount = amount + 1 RETURNING amount`,
        )
        .bind(today, subject, kind)
        .first<{ amount: number }>();
      if ((row?.amount ?? 0) > max) return false;
    }
    return true;
  }
  /** Yesterday's counters are of no use to anyone. */
  async forgetUsage(): Promise<void> {
    await this.db.prepare("DELETE FROM usage WHERE day < ?").bind(day()).run();
  }

  // ------------------------------------------------------------ payments
  /** False when this payment is already written down: Telegram may repeat an update. */
  async pay(p: { charge: string; userId: number; stars: number; until: number }): Promise<boolean> {
    const done = await this.db
      .prepare(
        "INSERT INTO payments (charge_id, user_id, stars, until, at) VALUES (?, ?, ?, ?, ?) ON CONFLICT (charge_id) DO NOTHING",
      )
      .bind(p.charge, p.userId, p.stars, p.until, Date.now())
      .run();
    return done.meta.changes > 0;
  }
  /** Until when a person has paid, 0 when never. */
  async paidUntil(userId: number): Promise<number> {
    const until = await this.db
      .prepare("SELECT MAX(until) AS until FROM payments WHERE user_id = ? AND refunded = 0")
      .bind(userId)
      .first<number>("until");
    return until ?? 0;
  }
  lastPayment(userId: number): Promise<{ charge_id: string; stars: number } | null> {
    return this.db
      .prepare(
        "SELECT charge_id, stars FROM payments WHERE user_id = ? AND refunded = 0 AND stars > 0 ORDER BY at DESC LIMIT 1",
      )
      .bind(userId)
      .first<{ charge_id: string; stars: number }>();
  }
  /** Whose payment was given back; null when it is unknown or already marked. */
  refunded(charge: string): Promise<number | null> {
    return this.db
      .prepare("UPDATE payments SET refunded = 1, settled = 0 WHERE charge_id = ? AND refunded = 0 RETURNING user_id")
      .bind(charge)
      .first<number>("user_id");
  }
  /** `until` is what the cloud was told: a payment that came in meanwhile stays waiting. */
  async settled(userId: number, until: number): Promise<void> {
    await this.db
      .prepare("UPDATE payments SET settled = 1 WHERE user_id = ? AND (refunded = 1 OR until <= ?)")
      .bind(userId, until)
      .run();
  }
  async unsettled(): Promise<number[]> {
    const { results } = await this.db
      .prepare("SELECT DISTINCT user_id FROM payments WHERE settled = 0 ORDER BY at LIMIT 20")
      .all<{ user_id: number }>();
    return results.map((r) => r.user_id);
  }

  async wait(userId: number): Promise<void> {
    await this.db
      .prepare("INSERT INTO pro_wait (user_id, at) VALUES (?, ?) ON CONFLICT (user_id) DO NOTHING")
      .bind(userId, Date.now())
      .run();
  }
  async waits(userId: number): Promise<boolean> {
    return (await this.db.prepare("SELECT at FROM pro_wait WHERE user_id = ?").bind(userId).first("at")) !== null;
  }
  async waiting(limit: number): Promise<number[]> {
    const { results } = await this.db
      .prepare("SELECT user_id FROM pro_wait ORDER BY at LIMIT ?")
      .bind(limit)
      .all<{ user_id: number }>();
    return results.map((r) => r.user_id);
  }
  async told(userId: number): Promise<void> {
    await this.db.prepare("DELETE FROM pro_wait WHERE user_id = ?").bind(userId).run();
  }

  // --------------------------------------------------------- closed chat
  async joined(userId: number): Promise<void> {
    await this.db
      .prepare("INSERT INTO club_members (user_id, at) VALUES (?, ?) ON CONFLICT (user_id) DO NOTHING")
      .bind(userId, Date.now())
      .run();
  }
  async left(userId: number): Promise<void> {
    await this.db.prepare("DELETE FROM club_members WHERE user_id = ?").bind(userId).run();
  }
  /** Members whose paid time is over. */
  async lapsed(limit: number): Promise<number[]> {
    const { results } = await this.db
      .prepare(
        `SELECT user_id FROM club_members m WHERE NOT EXISTS
           (SELECT 1 FROM payments WHERE user_id = m.user_id AND refunded = 0 AND until > ?) LIMIT ?`,
      )
      .bind(Date.now(), limit)
      .all<{ user_id: number }>();
    return results.map((r) => r.user_id);
  }

  // ------------------------------------------------------------ mailings
  async addCast(kind: Cast["kind"], body: string): Promise<void> {
    await this.db
      .prepare("INSERT INTO casts (kind, body, created_at) VALUES (?, ?, ?)")
      .bind(kind, body, Date.now())
      .run();
  }
  nextCast(): Promise<Cast | null> {
    return this.db.prepare("SELECT * FROM casts WHERE done = 0 ORDER BY id LIMIT 1").first<Cast>();
  }
  async audience(afterId: number, limit: number, club = false): Promise<User[]> {
    const who = club
      ? "EXISTS (SELECT 1 FROM payments WHERE user_id = users.id AND refunded = 0 AND until > ?3)"
      : "subscribed = 1 AND ?3 > 0";
    const { results } = await this.db
      .prepare(`SELECT * FROM users WHERE ${who} AND blocked = 0 AND id > ?1 ORDER BY id LIMIT ?2`)
      .bind(afterId, limit, Date.now())
      .all<User>();
    return results;
  }
  async saveCast(cast: Cast, done: boolean): Promise<void> {
    await this.db
      .prepare("UPDATE casts SET after_id = ?, sent = ?, failed = ?, done = ? WHERE id = ?")
      .bind(cast.after_id, cast.sent, cast.failed, done ? 1 : 0, cast.id)
      .run();
  }

  async stats(): Promise<
    Record<
      | "people"
      | "today"
      | "week"
      | "active"
      | "subscribed"
      | "blocked"
      | "open"
      | "tickets"
      | "helped"
      | "asked"
      | "payers"
      | "club"
      | "waiting"
      | "stars",
      number
    >
  > {
    const now = Date.now();
    const start = Date.parse(`${day(now)}T00:00:00Z`);
    const row = await this.db
      .prepare(
        `SELECT
          (SELECT COUNT(*) FROM users) AS people,
          (SELECT COUNT(*) FROM users WHERE joined_at >= ?1) AS today,
          (SELECT COUNT(*) FROM users WHERE joined_at >= ?2) AS week,
          (SELECT COUNT(*) FROM users WHERE seen_at >= ?2) AS active,
          (SELECT COUNT(*) FROM users WHERE subscribed = 1 AND blocked = 0) AS subscribed,
          (SELECT COUNT(*) FROM users WHERE blocked = 1) AS blocked,
          (SELECT COUNT(*) FROM tickets WHERE status = 'open') AS open,
          (SELECT COUNT(*) FROM tickets) AS tickets,
          (SELECT COUNT(*) FROM tickets WHERE helped = 1) AS helped,
          (SELECT COALESCE(SUM(amount), 0) FROM usage WHERE day = ?3 AND subject = 'all' AND kind = 'ask') AS asked,
          (SELECT COUNT(DISTINCT user_id) FROM payments WHERE refunded = 0 AND until > ?4) AS payers,
          (SELECT COUNT(*) FROM club_members) AS club,
          (SELECT COUNT(*) FROM pro_wait) AS waiting,
          (SELECT COALESCE(SUM(stars), 0) FROM payments WHERE refunded = 0 AND at >= ?5) AS stars`,
      )
      .bind(start, now - 7 * 86_400_000, day(now), now, now - 30 * 86_400_000)
      .first<Record<string, number>>();
    return row as Awaited<ReturnType<Store["stats"]>>;
  }
}
