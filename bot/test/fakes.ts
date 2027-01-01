// A chat that behaves like Telegram's, and D1 on top of node:sqlite.
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import type { Ai } from "../src/ask";
import { Bot, forgetOwner } from "../src/bot";
import { forgetEmoji } from "../src/emoji";
import { forgetReleases, type Release } from "../src/releases";
import { forgetMedia } from "../src/stage";
import { Store } from "../src/store";
import { Telegram } from "../src/telegram";

type Value = string | number | null;
class Statement {
  constructor(
    private db: DatabaseSync,
    private sql: string,
    private values: Value[] = [],
  ) {}
  bind(...values: Value[]) {
    return new Statement(this.db, this.sql, values);
  }
  run() {
    return this.exec();
  }
  exec() {
    const statement = this.db.prepare(this.sql);
    // D1 numbers parameters the same way: ?1 may be used many times.
    const reads = /^\s*SELECT/i.test(this.sql) || /RETURNING/i.test(this.sql);
    const results = reads ? (statement.all(...this.values) as Record<string, Value>[]).map((r) => ({ ...r })) : [];
    const changes = reads ? results.length : Number(statement.run(...this.values).changes);
    return { results, success: true, meta: { changes } };
  }
  async all() {
    return this.exec();
  }
  async first(column?: string) {
    const row = this.exec().results[0];
    return row ? (column ? (row[column] ?? null) : row) : null;
  }
}

export function database(): D1Database {
  const db = new DatabaseSync(":memory:");
  for (const name of ["0001_init", "0002_payments", "0003_club"])
    db.exec(readFileSync(new URL(`../migrations/${name}.sql`, import.meta.url), "utf8"));
  return {
    prepare: (sql: string) => new Statement(db, sql),
    batch: async (list: Statement[]) => list.map((s) => s.exec()),
  } as unknown as D1Database;
}

// biome-ignore lint/suspicious/noExplicitAny: bodies of a fake server
export type Body = any;
export interface Message {
  id: number;
  mine: boolean;
  html: string;
  keys: { text: string; callback_data?: string; url?: string; style?: string }[][];
  loud: boolean;
}

const ALLOWED = new Set(
  "b i u s code h1 h2 h3 p br footer hr ul ol li blockquote a table tr th td details summary video img audio tg-document tg-time cite tg-emoji".split(
    " ",
  ),
);
const VOID = new Set(["br", "hr", "img"]);

/** What Telegram would refuse: unknown tags, bad nesting, unescaped text, too much of it. */
export function checkHtml(html: string): void {
  const open: string[] = [];
  let blocks = 0;
  const rest = html.replace(
    /<(\/?)([a-z][a-z0-9-]*)((?:\s+[a-z-]+(?:="[^"<>]*")?)*)\s*(\/?)>/g,
    (all, close, tag, _attrs, self) => {
      if (!ALLOWED.has(tag)) throw new Error(`tag ${all}`);
      if (/^(h\d|p|li|tr|blockquote|details|video|img|audio|tg-document|footer|table)$/.test(tag) && !close)
        blocks += 1;
      if (VOID.has(tag) || self) return "";
      if (close) {
        if (open.pop() !== tag) throw new Error(`nesting at ${all} in ${html.slice(0, 300)}`);
      } else open.push(tag);
      return "";
    },
  );
  if (open.length) throw new Error(`not closed: ${open.join(", ")}`);
  if (/[<>]/.test(rest))
    throw new Error(`stray bracket: ${rest.slice(Math.max(rest.search(/[<>]/) - 40, 0)).slice(0, 80)}`);
  if (/&(?!amp;|lt;|gt;|quot;)/.test(rest)) throw new Error("stray ampersand");
  if (rest.length > 32768 || blocks > 500) throw new Error(`too long: ${rest.length} characters, ${blocks} blocks`);
}

export class FakeTelegram {
  chats = new Map<number, Map<number, Message>>();
  calls: { method: string; body: Body }[] = [];
  /** Return a description to refuse the call. */
  refuse: (method: string, body: Body) => string | undefined = () => undefined;
  stickers: string[] = [];
  private next = 100;

  chat(id: number) {
    const chat = this.chats.get(id) ?? new Map<number, Message>();
    this.chats.set(id, chat);
    return chat;
  }
  /** The messages a person sees. */
  seen(id: number) {
    return [...this.chat(id).values()];
  }
  incoming(chatId: number): number {
    const id = this.next++;
    this.chat(chatId).set(id, { id, mine: false, html: "", keys: [], loud: false });
    return id;
  }

  fetch = async (input: Parameters<typeof fetch>[0], init?: Parameters<typeof fetch>[1]): Promise<Response> => {
    const url = String(input);
    if (url.includes("/file/bot")) return new Response(new Uint8Array([1, 2, 3]));
    const method = url.split("/").at(-1) ?? "";
    const body = (
      init?.body instanceof FormData
        ? Object.fromEntries([...init.body].map(([k, v]) => [k, k === "stickers" ? JSON.parse(String(v)) : v]))
        : JSON.parse(String(init?.body))
    ) as Body;
    this.calls.push({ method, body });
    const no = (description: string, code = 400) =>
      Response.json({ ok: false, error_code: code, description }, { status: code });
    const refused = this.refuse(method, body);
    if (refused) return no(refused, refused.startsWith("Forbidden") ? 403 : 400);
    const ok = (result: unknown) => Response.json({ ok: true, result });
    const paint = (id: number, loud: boolean): Response => {
      checkHtml(body.rich_message.html);
      const keys = (body.reply_markup?.inline_keyboard ?? []) as Message["keys"];
      for (const b of keys.flat()) {
        if (!b.text || new TextEncoder().encode(b.callback_data ?? "").length > 64)
          throw new Error(`button ${JSON.stringify(b)}`);
        if (Object.keys(b).filter((k) => !["text", "style", "icon_custom_emoji_id"].includes(k)).length !== 1)
          throw new Error(`button ${JSON.stringify(b)}`);
      }
      for (const [, name] of body.rich_message.html.matchAll(/tg:\/\/(?!user)\w+\?id=(\w+)/g)) {
        if (!body.rich_message.media?.some((m: Body) => m.id === name)) return no(`wrong file identifier ${name}`);
      }
      this.chat(body.chat_id).set(id, { id, mine: true, html: body.rich_message.html, keys, loud });
      const gif = body.rich_message.media?.find((m: Body) => m.media.type === "animation");
      return ok({
        message_id: id,
        rich_message: { blocks: gif ? [{ type: "animation", animation: { file_id: "saved-gif" } }] : [] },
      });
    };
    switch (method) {
      case "sendRichMessage":
        return paint(this.next++, !body.disable_notification);
      case "editMessageText": {
        const old = this.chat(body.chat_id).get(body.message_id);
        if (!old?.mine) return no("Bad Request: message to edit not found");
        if (
          old.html === body.rich_message.html &&
          JSON.stringify(old.keys) === JSON.stringify(body.reply_markup?.inline_keyboard ?? [])
        ) {
          return no("Bad Request: message is not modified");
        }
        return paint(body.message_id, old.loud);
      }
      case "deleteMessage":
        return this.chat(body.chat_id).delete(body.message_id)
          ? ok(true)
          : no("Bad Request: message to delete not found");
      case "sendAnimation": {
        const id = this.next++;
        this.chat(body.chat_id).set(id, { id, mine: true, html: "", keys: [], loud: false });
        return ok({ message_id: id, animation: { file_id: `gif-${body.animation}` } });
      }
      case "getStickerSet":
        return this.stickers.length
          ? ok({ stickers: this.stickers.map((s) => ({ custom_emoji_id: `id-${s}` })) })
          : no("Bad Request: STICKERSET_INVALID");
      case "createNewStickerSet":
        for (const s of body.stickers)
          if (!(body[s.sticker.slice(9)] instanceof Blob)) return no("Bad Request: file missing");
        this.stickers = body.stickers.map((s: Body) => s.sticker.slice(9));
        return ok(true);
      case "createChatInviteLink":
        return ok({ invite_link: `https://t.me/+club${body.chat_id}` });
      case "createInvoiceLink":
        return ok(`https://t.me/$invoice-${body.payload}`);
      case "getFile":
        return ok({ file_path: "voice/1.oga" });
      default:
        return ok(true);
    }
  };
}

export const RELEASES: Release[] = (
  JSON.parse(readFileSync(new URL("../../site/next/data/releases.json", import.meta.url), "utf8")) as Release[]
).slice(0, 3);

export function sse(...pieces: string[]): ReadableStream<Uint8Array> {
  const bytes = new TextEncoder().encode(
    `${pieces.map((p) => `data: ${JSON.stringify({ response: p })}\n\n`).join("")}data: [DONE]\n\n`,
  );
  return new ReadableStream({
    start(c) {
      // Split in awkward places on purpose.
      for (let i = 0; i < bytes.length; i += 7) c.enqueue(bytes.slice(i, i + 7));
      c.close();
    },
  });
}

export async function world(ai: Ai = { run: async () => sse("Готово.") }) {
  forgetOwner();
  forgetMedia();
  forgetEmoji();
  forgetReleases();
  const tg = new FakeTelegram();
  const cloud = {
    plans: new Map<string, number>(),
    down: false,
    left: 20,
    balance: async () => {
      if (cloud.down) throw new Error("cloud is down");
      return cloud.left;
    },
    grant: async (source: string, until: number) => {
      if (cloud.down) throw new Error("cloud is down");
      cloud.plans.set(source, until);
      return `JV-${source}`;
    },
  };
  const store = new Store(database());
  await store.set("releases", JSON.stringify(RELEASES));
  const bot = new Bot(new Telegram("TOKEN", tg.fetch as typeof fetch), store, ai, {
    origin: "https://bot.test",
    ownerCode: "secret-code",
    username: "desk_voice_bot",
    file: async (path) => new Blob([path]),
    askPerPerson: 3,
    askPerDay: 100,
    stars: 400,
    cloud,
  });
  let update = 1;
  const person = (id: number, language_code = "ru") => {
    const from = { id, first_name: `Имя <${id}> & "Ко"`, language_code };
    const chat = { id, type: "private" };
    return {
      id,
      send: (message: Body) =>
        bot.handle({
          update_id: update++,
          message: {
            message_id: tg.incoming(id),
            date: 1,
            chat,
            from,
            ...(typeof message === "string" ? { text: message } : message),
          },
        }),
      /** The last step before paying: what Telegram is told. */
      checkout: async (stars = 400) => {
        await bot.handle({
          update_id: update++,
          pre_checkout_query: {
            id: "c",
            from,
            currency: "XTR",
            total_amount: stars,
            invoice_payload: `cloud:${stars}`,
          },
        });
        return tg.calls.filter((c) => c.method === "answerPreCheckoutQuery").at(-1)?.body;
      },
      /** Presses a button that is really on the screen. */
      press: async (data: string) => {
        const holder = tg.seen(id).find((m) => m.keys.flat().some((k) => k.callback_data === data));
        if (!holder)
          throw new Error(
            `no button ${data}; there are ${tg
              .seen(id)
              .flatMap((m) => m.keys.flat().map((k) => k.callback_data ?? k.url))
              .join(", ")}`,
          );
        await bot.handle({
          update_id: update++,
          callback_query: { id: "q", from, data, message: { message_id: holder.id, date: 1, chat } },
        });
      },
      /** A forged press: the button is not there. */
      forge: (data: string, message_id = tg.seen(id)[0]?.id ?? 1, date = 1) =>
        bot.handle({
          update_id: update++,
          callback_query: { id: "q", from, data, message: { message_id, date, chat } },
        }),
      get screen() {
        const all = tg.seen(id);
        if (all.length !== 1) throw new Error(`expected one message, there are ${all.length}`);
        return all[0] as Message;
      },
    };
  };
  /** The bot's own rights in a group change. */
  const group = (from: number, member: Body, chat: Body = {}) =>
    bot.handle({
      update_id: update++,
      my_chat_member: {
        chat: { id: -100, type: "supergroup", ...chat },
        from: { id: from, first_name: "x" },
        new_chat_member: member,
      },
    });
  const knock = (from: number, chat = -100) =>
    bot.handle({
      update_id: update++,
      chat_join_request: { chat: { id: chat, type: "supergroup" }, from: { id: from, first_name: "x" } },
    });
  return { tg, store, bot, person, cloud, group, knock };
}
