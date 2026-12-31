// What happens on every update.
import { type Ai, askModel, hear, parseTalk, remember } from "./ask";
import { copy, fill } from "./copy";
import { ensureEmoji } from "./emoji";
import { compareVersions, readReleases, refreshReleases } from "./releases";
import * as S from "./screens";
import { Stage } from "./stage";
import type { Kind, Store, Ticket, User } from "./store";
import type { Telegram, TgMessage, Update } from "./telegram";
import { type Attachment, cut, esc, type Screen } from "./ui";

export interface Config {
  /** Public address of the Worker: Telegram takes the animations from it once. */
  origin: string;
  ownerCode: string;
  username: string;
  /** A file from public/. */
  file: (path: string) => Promise<Blob>;
  askPerPerson: number;
  askPerDay: number;
}

const KINDS: Kind[] = ["bug", "idea", "question", "love"];
const isKind = (x: string | undefined): x is Kind => KINDS.includes(x as Kind);
const LETTERS_PER_DAY = 10;
const LINES_PER_DAY = 60;
const VOICE_SECONDS = 60;
/** Workers keep a finished webhook alive for 30 s; the answer has to fit. */
const ANSWER_MS = 24_000;
const EDIT_MS = 1100;
const CAST_BATCH = 20;
const OWNER_IDLE_MS = 5 * 60_000;
const SECTIONS = ["download", "news", "skills", "help", "feedback", "ask", "tickets", "settings", "admin"] as const;

const sleep = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));
let ownerId: number | null = null;
export function forgetOwner(): void {
  ownerId = null;
}

export function attachment(m: TgMessage): Attachment | undefined {
  const photo = m.photo?.at(-1);
  if (photo) return { kind: "photo", id: photo.file_id };
  if (m.video) return { kind: "video", id: m.video.file_id };
  // Animations arrive together with a `document` copy of themselves.
  if (m.animation) return { kind: "animation", id: m.animation.file_id };
  if (m.voice) return { kind: "voice_note", id: m.voice.file_id };
  if (m.audio) return { kind: "audio", id: m.audio.file_id };
  if (m.video_note) return { kind: "video", id: m.video_note.file_id };
  if (m.document) return { kind: "document", id: m.document.file_id };
  return undefined;
}

export class Bot {
  readonly stage: Stage;
  constructor(
    private readonly tg: Telegram,
    private readonly store: Store,
    private readonly ai: Ai,
    private readonly config: Config,
  ) {
    this.stage = new Stage(tg, store, config.origin);
  }

  async handle(update: Update): Promise<void> {
    if (update.message) return this.onMessage(update.message);
    if (update.callback_query) return this.onButton(update.callback_query);
    if (update.inline_query) return this.onInline(update.inline_query);
    const member = update.my_chat_member;
    if (member?.chat.type === "private") {
      await this.store.patch(member.chat.id, { blocked: member.new_chat_member.status === "kicked" ? 1 : 0 });
    }
  }

  private async owner(): Promise<number | null> {
    ownerId ??= Number(await this.store.get("owner")) || null;
    return ownerId;
  }

  // ------------------------------------------------------------- screens
  private async homeScreen(u: User): Promise<Screen> {
    const [releases, tickets, owner] = await Promise.all([
      readReleases(this.store),
      this.store.ticketsOf(u.id),
      this.owner(),
    ]);
    return S.home(u, {
      latest: releases[0],
      tickets: tickets.length > 0,
      unread: tickets.some((t) => t.unread),
      owner: owner === u.id,
    });
  }

  private async section(u: User, name: (typeof SECTIONS)[number]): Promise<Screen> {
    switch (name) {
      case "download":
        return S.download(u, (await readReleases(this.store))[0]);
      case "news":
        return S.news(u, await readReleases(this.store), 0);
      case "skills":
        return S.skills(u, "fast");
      case "help":
        return S.help(u);
      case "feedback":
        return S.feedbackPick(u);
      case "ask":
        return S.askHint(u);
      case "tickets":
        return S.tickets(u, await this.store.ticketsOf(u.id));
      case "settings":
        return S.settings(u);
      case "admin":
        return (await this.owner()) === u.id ? S.admin(await this.store.stats()) : this.homeScreen(u);
    }
  }

  // ------------------------------------------------------------ messages
  private async onMessage(m: TgMessage): Promise<void> {
    if (m.chat.type !== "private" || !m.from || m.from.is_bot) return;
    const u = await this.store.touch(m.from);
    // The chat stays clean: whatever arrives is taken in and removed.
    const tidy = this.stage.drop(m.chat.id, m.message_id);
    try {
      await this.read(u, m);
    } finally {
      await tidy;
    }
  }

  private async read(u: User, m: TgMessage): Promise<void> {
    const text = (m.text ?? m.caption ?? "").trim();
    const command = m.text?.match(/^\/([a-z]+)(?:@\w+)?(?:\s+(\S+))?/i);
    if (command) return this.onCommand(u, command[1]?.toLowerCase() ?? "", command[2] ?? "");
    const file = attachment(m);
    if (!text && !file) {
      if (!u.screen_id) await this.stage.push(u, await this.homeScreen(u));
      return;
    }
    const [mode = "", arg = ""] = u.mode.split(":");
    if (mode === "reply" && u.id === (await this.owner())) return this.ownerReply(u, Number(arg), text, file);
    if (mode === "cast" && u.id === (await this.owner())) return this.castDraft(u, text);
    if (mode === "thread") return this.threadLine(u, Number(arg), text, file);
    if (mode === "fb" && isKind(arg)) return this.draftLine(u, arg, m, text, file);
    if (m.voice) return this.askByVoice(u, m.voice);
    // A picture out of nowhere is almost always a bug report.
    if (file) return this.draftLine(u, "bug", m, text, file);
    return this.ask(u, text);
  }

  private async onCommand(u: User, name: string, arg: string): Promise<void> {
    if (name === "start") {
      if (arg.startsWith("own_")) return this.claimOwner(u, arg.slice(4));
      const wanted = SECTIONS.find((s) => s === arg);
      return void (await this.stage.push(u, wanted ? await this.section(u, wanted) : await this.homeScreen(u)));
    }
    const wanted = SECTIONS.find((s) => s === name);
    await this.stage.show(u, wanted ? await this.section(u, wanted) : await this.homeScreen(u));
  }

  /** The one-time link that makes a person the author. */
  private async claimOwner(u: User, code: string): Promise<void> {
    if (this.config.ownerCode && code === this.config.ownerCode && (await this.store.claim("owner", String(u.id)))) {
      ownerId = u.id;
      await this.stage.push(u, S.admin(await this.store.stats()));
      if (await this.makeEmoji(u.id)) await this.stage.show(u, S.admin(await this.store.stats()));
      return;
    }
    await this.stage.push(u, await this.homeScreen(u));
  }

  private makeEmoji(owner: number): Promise<boolean> {
    return ensureEmoji(this.tg, this.store, { owner, username: this.config.username, file: this.config.file }).catch(
      (e) => {
        console.error("emoji:", e instanceof Error ? e.message : e);
        return false;
      },
    );
  }

  // ------------------------------------------------------------- letters
  private async draftLine(
    u: User,
    kind: Kind,
    m: TgMessage & { media_group_id?: string },
    text: string,
    file?: Attachment,
  ): Promise<void> {
    const fits = await this.store.addDraft(u.id, text, file);
    if (m.media_group_id) {
      // An album comes as separate updates: only the last of them paints.
      await sleep(700);
      if ((await this.store.rev(u.id)) !== u.rev) return;
    }
    const note = fits ? "" : copy[u.lang].feedback.full;
    await this.stage.show(u, S.feedbackWrite(u, kind, await this.store.draft(u.id), note), `fb:${kind}`);
  }

  private async submit(u: User, kind: Kind): Promise<void> {
    if (!(await this.store.draft(u.id)).length) return this.stage.show(u, S.feedbackWrite(u, kind, []), `fb:${kind}`);
    if (!(await this.store.spend("letter", [[String(u.id), LETTERS_PER_DAY]]))) {
      return this.stage.show(u, S.feedbackPick(u, copy[u.lang].feedback.limit));
    }
    const id = await this.store.submit(u.id, kind, u.os);
    if (id === null) return;
    await this.stage.show(u, S.sent(u, id), `thread:${id}`);
    await this.notifyOwner();
  }

  private async openTicket(u: User, id: number, note = ""): Promise<void> {
    const x = await this.store.ticket(id);
    if (!x || x.user_id !== u.id) return this.stage.show(u, S.tickets(u, await this.store.ticketsOf(u.id)));
    if (x.unread) await this.store.setTicket(id, { unread: 0 });
    await this.stage.show(u, S.ticket(u, x, await this.store.thread(id), { note }), `thread:${id}`);
  }

  private async threadLine(u: User, id: number, text: string, file?: Attachment): Promise<void> {
    const x = await this.store.ticket(id);
    if (!x || x.user_id !== u.id) return this.ask(u, text);
    if (!(await this.store.spend("line", [[String(u.id), LINES_PER_DAY]])))
      return this.openTicket(u, id, copy[u.lang].feedback.limit);
    await this.store.say(x, u.id, false, text, file);
    await this.openTicket(u, id);
    await this.notifyOwner();
  }

  // -------------------------------------------------------------- author
  private async openForOwner(u: User, id: number, note = ""): Promise<void> {
    const x = await this.store.ticket(id);
    if (!x) return this.stage.show(u, S.inbox(await this.store.inbox()));
    const [person, posts] = await Promise.all([this.store.user(x.user_id), this.store.thread(id)]);
    await this.stage.show(u, S.ownerTicket(x, person, posts, note), `reply:${id}`);
  }

  private async ownerReply(u: User, id: number, text: string, file?: Attachment): Promise<void> {
    const x = await this.store.ticket(id);
    const person = x && (await this.store.user(x.user_id));
    if (!x || !person) return this.openForOwner(u, id);
    await this.store.say(x, u.id, true, text, file);
    const fresh = (await this.store.ticket(id)) as Ticket;
    // The author writing to themselves must not lose the panel.
    if (person.id === u.id) return this.openForOwner(u, id, "Ответ сохранён. Это твоё собственное обращение.");
    const screen = S.ticket(person, fresh, await this.store.thread(id), { push: true });
    const reached = await this.stage.push(person, screen, { mode: `thread:${id}`, notify: true });
    await this.openForOwner(
      u,
      id,
      reached ? "Ответ доставлен. Можно дописать ещё." : "Человек остановил бота, ответ не дошёл.",
    );
  }

  /** Tells the author about new letters without tearing a reply they are writing. */
  async notifyOwner(): Promise<void> {
    const id = await this.owner();
    if (!id) return;
    const [me, list, told] = await Promise.all([this.store.user(id), this.store.inbox(), this.store.get("owner_told")]);
    const since = Number(told ?? 0);
    const news = list.filter((t) => t.updated_at > since);
    const newest = news.at(-1);
    if (!me || !newest) return;
    const busy = me.mode !== "";
    if (busy && Date.now() - me.seen_at < OWNER_IDLE_MS) return;
    await this.store.set("owner_told", String(newest.updated_at));
    if (news.length === 1 && !busy) {
      const [person, posts] = await Promise.all([this.store.user(newest.user_id), this.store.thread(newest.id)]);
      await this.stage.push(me, S.ownerTicket(newest, person, posts), { mode: `reply:${newest.id}`, notify: true });
    } else {
      await this.stage.push(me, S.inbox(list), { notify: true });
    }
  }

  private async castDraft(u: User, text: string): Promise<void> {
    if (text) await this.store.set("cast_draft", text);
    await this.stage.show(u, S.castWrite((await this.store.stats()).subscribed, text || null), "cast");
  }

  // ----------------------------------------------------------- assistant
  private async askByVoice(u: User, voice: { file_id: string; duration?: number }): Promise<void> {
    const c = copy[u.lang].ask;
    if ((voice.duration ?? 0) > VOICE_SECONDS) return this.stage.show(u, S.askFailed(u, c.long, null));
    if (!(await this.allowed(u))) return this.stage.show(u, S.askFailed(u, c.limit, null));
    await this.stage.show(u, S.thinking(u, null));
    let text = "";
    try {
      text = await hear(this.ai, await this.tg.download(voice.file_id));
    } catch (e) {
      console.error("hear:", e instanceof Error ? e.message : e);
    }
    if ((await this.store.rev(u.id)) !== u.rev) return;
    if (!text) return this.stage.show(u, S.askFailed(u, c.silent, null));
    await this.reply(u, text);
  }

  private allowed(u: User): Promise<boolean> {
    return this.store.spend("ask", [
      [String(u.id), this.config.askPerPerson],
      ["all", this.config.askPerDay],
    ]);
  }

  private async ask(u: User, text: string): Promise<void> {
    if (!text) return this.stage.show(u, S.askHint(u));
    if (await this.allowed(u)) return this.reply(u, text);
    // The question is kept, so «call a human» can still send it.
    await this.store.patch(u.id, { talk: remember(parseTalk(u.talk), { q: text, a: "" }) });
    await this.stage.show(u, S.askFailed(u, copy[u.lang].ask.limit, text));
  }

  private async reply(u: User, question: string): Promise<void> {
    const q = cut(question, 1000);
    const talk = parseTalk(u.talk).filter((t) => t.a);
    const started = Date.now();
    const current = async () => (await this.store.rev(u.id)) === u.rev;
    let a = "";
    try {
      const [releases] = await Promise.all([readReleases(this.store), this.stage.show(u, S.thinking(u, q))]);
      const words = await askModel(this.ai, {
        question: q,
        talk,
        lang: u.lang,
        version: releases[0]?.version ?? "unknown",
      });
      let painted = Date.now();
      for await (const piece of words) {
        a += piece;
        if (Date.now() - started > ANSWER_MS) break;
        if (a.length > 60 && Date.now() - painted > EDIT_MS) {
          // The person went to another screen: it is theirs now.
          if (!(await current())) return;
          await this.stage.show(u, S.answer(u, { q, a: `${a.trimEnd()}…` }, false));
          painted = Date.now();
        }
      }
    } catch (e) {
      console.error("ask:", e instanceof Error ? e.message : e);
    }
    a = a.trim();
    await this.store.patch(u.id, { talk: remember(talk, { q, a }) });
    if (!(await current())) return;
    await this.stage.show(u, a ? S.answer(u, { q, a }, true) : S.askFailed(u, copy[u.lang].ask.failed, q));
  }

  // ------------------------------------------------------------- buttons
  private async onButton(q: NonNullable<Update["callback_query"]>): Promise<void> {
    const u = await this.store.touch(q.from);
    if (!q.data || q.message?.chat.type !== "private") return;
    // `date` 0: Telegram no longer shows us this message, it cannot be edited.
    if (q.message.date) await this.stage.adopt(u, q.message.message_id);
    else u.screen_id = null;
    const [name = "", a = "", b = "", c = ""] = q.data.split(":");
    const show = (screen: Screen, mode?: string) => this.stage.show(u, screen, mode);
    const mine = async () => (await this.owner()) === u.id;
    const text = copy[u.lang];

    switch (name) {
      case "home":
        return show(await this.homeScreen(u));
      case "dl":
        return show(await this.section(u, "download"));
      case "news":
        return show(S.news(u, await readReleases(this.store), Number(a) || 0));
      case "sk":
        return show(S.skills(u, (["fast", "screen", "day", "more"] as const).find((t) => t === a) ?? "fast"));
      case "help":
        return show(S.help(u));
      case "ask":
        return show(S.askHint(u));
      case "forget":
        await this.store.patch(u.id, { talk: "[]" });
        return show(S.askHint(u));
      case "human": {
        const last = parseTalk(u.talk).at(-1);
        await this.store.clearDraft(u.id);
        if (last) await this.store.addDraft(u.id, last.q);
        return show(S.feedbackWrite(u, "question", await this.store.draft(u.id)), "fb:question");
      }
      case "fb":
        if (!isKind(a)) return show(S.feedbackPick(u));
        return show(S.feedbackWrite(u, a, await this.store.draft(u.id)), `fb:${a}`);
      case "os":
        u.os = a === "mac" ? "mac" : "win";
        await this.store.patch(u.id, { os: u.os });
        if (!isKind(b)) return show(S.feedbackPick(u));
        return show(S.feedbackWrite(u, b, await this.store.draft(u.id)), `fb:${b}`);
      case "clear":
        await this.store.clearDraft(u.id);
        return isKind(a) ? show(S.feedbackWrite(u, a, []), `fb:${a}`) : show(S.feedbackPick(u));
      case "send":
        return isKind(a) ? this.submit(u, a) : show(S.feedbackPick(u));
      case "tks":
        return show(S.tickets(u, await this.store.ticketsOf(u.id)));
      case "tk":
        return this.openTicket(u, Number(a));
      case "ok":
      case "no": {
        const x = await this.store.ticket(Number(a));
        if (x?.user_id === u.id)
          await this.store.setTicket(
            x.id,
            name === "ok" ? { helped: 1, status: "closed", unread: 0 } : { helped: 0, unread: 0 },
          );
        return this.openTicket(u, Number(a), name === "ok" ? text.ticket.thanks : text.ticket.sorry);
      }
      case "set":
        return show(S.settings(u));
      case "sub":
        u.subscribed = a === "1" ? 1 : 0;
        await this.store.patch(u.id, { subscribed: u.subscribed });
        if (b === "news") return show(S.news(u, await readReleases(this.store), Number(c) || 0));
        return show(b === "set" ? S.settings(u) : await this.homeScreen(u));
      case "lang":
        u.lang = a === "en" ? "en" : "ru";
        await this.store.patch(u.id, { lang: u.lang });
        return show(S.settings(u));
      case "wipe":
        return show(S.wipe(u));
      case "wipe!":
        await show(S.wiped(u));
        return this.store.erase(u.id);
    }

    if (!(await mine())) return show(await this.homeScreen(u));
    switch (name) {
      case "adm":
        return show(S.admin(await this.store.stats()));
      case "inbox":
        return show(S.inbox(await this.store.inbox()));
      case "own":
        return this.openForOwner(u, Number(a));
      case "close":
      case "open":
        await this.store.setTicket(Number(a), { status: name === "close" ? "closed" : "open" });
        return name === "close" ? show(S.inbox(await this.store.inbox())) : this.openForOwner(u, Number(a));
      case "cast":
        await this.store.set("cast_draft", "");
        return show(S.castWrite((await this.store.stats()).subscribed, null), "cast");
      case "cast!": {
        const body = await this.store.get("cast_draft");
        if (body) {
          // Cleared first: a double tap must not send it twice.
          await this.store.set("cast_draft", "");
          await this.store.addCast("text", body);
        }
        return show(S.admin(await this.store.stats()));
      }
      default:
        return show(await this.homeScreen(u));
    }
  }

  // -------------------------------------------------------------- inline
  private async onInline(q: NonNullable<Update["inline_query"]>): Promise<void> {
    const lang = /^(ru|uk|be|kk)/.test(q.from.language_code ?? "ru") ? "ru" : "en";
    const c = copy[lang];
    const [releases, gif] = await Promise.all([readReleases(this.store), this.stage.gifId("home")]);
    const latest = releases[0];
    const open = { text: c.share.open, url: `https://t.me/${this.config.username}`, style: "primary" };
    const get = { text: c.nav.download, url: `https://t.me/${this.config.username}?start=download` };
    const card = (id: string, title: string, description: string, html: string, file?: string) => ({
      type: "article",
      id,
      title,
      description,
      thumbnail_url: `${this.config.origin}/gif/thumb.jpg`,
      input_message_content: {
        rich_message: {
          html: `${file ? '<video src="tg://video?id=gif"></video>' : ""}${html}`,
          ...(file && { media: [{ id: "gif", media: { type: "animation", media: file } }] }),
        },
      },
      reply_markup: { inline_keyboard: [[open], [get]] },
    });
    const results = [card("share", c.share.title, c.share.text, `<h3>Jarvis</h3><p>${c.share.body}</p>`, gif)];
    if (latest) {
      const files = S.download({ lang } as User, latest);
      const links = files.keys.flat().filter((k) => typeof k.url === "string") as { text: string; url: string }[];
      const list = links.map((l) => `<li><a href="${esc(l.url)}">${esc(l.text)}</a></li>`).join("");
      results.push(
        card(
          "latest",
          fill(c.share.latest, { v: latest.version }),
          c.share.latestText,
          `<h3>Jarvis ${esc(latest.version)}</h3><ul>${list}</ul>`,
        ),
      );
    }
    await this.tg.call("answerInlineQuery", { inline_query_id: q.id, results, cache_time: 300 });
  }

  // ------------------------------------------------------------ schedule
  async tick(minute: number): Promise<void> {
    const jobs: Promise<unknown>[] = [this.sendCast(), this.notifyOwner()];
    if (minute % 5 === 0) jobs.push(this.checkRelease());
    if (minute === 7) jobs.push(this.store.forgetUsage());
    if (minute % 10 === 2) jobs.push(this.owner().then((id) => (id ? this.makeEmoji(id) : false)));
    for (const r of await Promise.allSettled(jobs))
      if (r.status === "rejected") console.error("tick:", r.reason?.message ?? r.reason);
  }

  async checkRelease(): Promise<void> {
    const latest = (await refreshReleases(this.store))[0];
    if (!latest) return;
    const told = await this.store.get("announced");
    if (told === null) return this.store.set("announced", latest.version);
    if (compareVersions(latest.version, told) <= 0) return;
    // Mac builds finish a little later than Windows; wait for them, but not forever.
    const age = Date.now() - Date.parse(latest.date ?? "");
    if (Object.keys(latest.files).length < 4 && age < 45 * 60_000) return;
    await this.store.set("announced", latest.version);
    await this.store.addCast("release", latest.version);
  }

  /** One portion of the current mailing. */
  async sendCast(): Promise<void> {
    const cast = await this.store.nextCast();
    if (!cast) return;
    const people = await this.store.audience(cast.after_id, CAST_BATCH);
    const releases = cast.kind === "release" ? await readReleases(this.store) : [];
    const index = Math.max(
      releases.findIndex((r) => r.version === cast.body),
      0,
    );
    for (const person of people) {
      const screen = cast.kind === "release" ? S.news(person, releases, index, true) : S.castMessage(person, cast.body);
      try {
        const reached = await this.stage.push(person, screen, { notify: true });
        cast[reached ? "sent" : "failed"] += 1;
      } catch (e) {
        console.error("cast:", e instanceof Error ? e.message : e);
        // Too fast: go on from the same person a minute later.
        if ((e as { code?: number }).code === 429) break;
        cast.failed += 1;
      }
      cast.after_id = person.id;
      await this.store.saveCast(cast, false);
    }
    if (people.length < CAST_BATCH && people.every((p) => p.id <= cast.after_id)) await this.store.saveCast(cast, true);
  }
}
