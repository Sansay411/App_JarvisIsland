// What happens on every update.
import { type Ai, askModel, hear, parseTalk, remember } from "./ask";
import { copy, fill } from "./copy";
import { ensureEmoji } from "./emoji";
import { compareVersions, readReleases, refreshReleases } from "./releases";
import * as S from "./screens";
import { Stage } from "./stage";
import type { Kind, Store, Ticket, User } from "./store";
import type { Telegram, TgChat, TgMessage, TgPayment, Update } from "./telegram";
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
  /** Price of Jarvis Cloud for a month, in Telegram Stars. */
  stars: number;
  cloud: Cloud;
}

/** The `Subscriptions` door of the jarvis-cloud Worker. */
export interface Cloud {
  /** Sets until when a payer may use the cloud; returns their access code. */
  grant(source: string, until: number): Promise<string>;
  /** Dollars left for the model. */
  balance(): Promise<number>;
}

/** The closed chat of subscribers. */
interface Club {
  id: number;
  /** Opens a request to join, which the bot answers. */
  link: string;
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
/** What the cloud gives for the price: LIMIT_CHAT and DEVICES in cloud/. */
const CLOUD_PER_DAY = 200;
const CLOUD_DEVICES = 3;
const DAY_MS = 86_400_000;
/** Telegram asks for 30 days exactly. */
const MONTH_S = 2_592_000;
/** Dollars on the model's account at which the author is told to top it up. */
const LOW_BALANCE = 3;
/** People handled by one run of the schedule. */
const PORTION = 20;
const SECTIONS = [
  "pro",
  "download",
  "news",
  "skills",
  "help",
  "feedback",
  "ask",
  "tickets",
  "settings",
  "admin",
] as const;

/** For `.catch`: logs what went wrong and goes on without a value. */
const failed = (what: string) => (e: unknown) => {
  console.error(`${what}:`, e instanceof Error ? e.message : e);
  return null;
};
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
    if (update.pre_checkout_query) return this.onCheckout(update.pre_checkout_query);
    if (update.chat_join_request) return this.onJoinRequest(update.chat_join_request);
    const member = update.my_chat_member;
    if (member?.chat.type === "private") {
      await this.store.patch(member.chat.id, { blocked: member.new_chat_member.status === "kicked" ? 1 : 0 });
    } else if (member) await this.onGroup(member);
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
      case "pro":
        return this.proScreen(u);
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
        return (await this.owner()) === u.id ? this.adminScreen() : this.homeScreen(u);
    }
  }

  private async adminScreen(): Promise<Screen> {
    const [stats, left, club] = await Promise.all([
      this.store.stats(),
      this.config.cloud.balance().catch(failed("balance")),
      this.club(),
    ]);
    return S.admin(stats, { left, club: !!club });
  }

  // ------------------------------------------------------------ messages
  private async onMessage(m: TgMessage): Promise<void> {
    if (m.refunded_payment) return this.onRefunded(m.refunded_payment.telegram_payment_charge_id);
    if (m.migrate_to_chat_id) return this.onMigration(m.chat.id, m.migrate_to_chat_id);
    if (m.chat.type !== "private" || !m.from || m.from.is_bot) return;
    const u = await this.store.touch(m.from);
    // The receipt stays in the chat.
    if (m.successful_payment) return this.onPayment(u, m.successful_payment);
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
    const command = m.text?.match(/^\/([a-z]+)(?:@\w+)?(?:\s+(\S+))?(?:\s+(\S+))?/i);
    if (command) return this.onCommand(u, command[1]?.toLowerCase() ?? "", command[2] ?? "", command[3]);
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

  private async onCommand(u: User, name: string, arg: string, more?: string): Promise<void> {
    if (name === "start") {
      if (arg.startsWith("own_")) return this.claimOwner(u, arg.slice(4));
      const wanted = SECTIONS.find((s) => s === arg);
      return void (await this.stage.push(u, wanted ? await this.section(u, wanted) : await this.homeScreen(u)));
    }
    if (name === "paysupport" || name === "support") {
      return this.stage.show(u, S.feedbackWrite(u, "question", await this.store.draft(u.id)), "fb:question");
    }
    if (name === "gift" && u.id === (await this.owner())) return this.gift(u, Number(arg) || 30, more);
    if (name === "refund" && u.id === (await this.owner())) return this.refund(u, Number(arg));
    const wanted = SECTIONS.find((s) => s === (name === "terms" ? "pro" : name));
    await this.stage.show(u, wanted ? await this.section(u, wanted) : await this.homeScreen(u));
  }

  /** The one-time link that makes a person the author. */
  private async claimOwner(u: User, code: string): Promise<void> {
    if (this.config.ownerCode && code === this.config.ownerCode && (await this.store.claim("owner", String(u.id)))) {
      ownerId = u.id;
      await this.stage.push(u, await this.adminScreen());
      if (await this.makeEmoji(u.id)) await this.stage.show(u, await this.adminScreen());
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

  // -------------------------------------------------------- Jarvis Cloud
  private async proScreen(u: User): Promise<Screen> {
    const [until, club] = await Promise.all([this.store.paidUntil(u.id), this.club()]);
    const base = {
      stars: this.config.stars,
      perDay: CLOUD_PER_DAY,
      devices: CLOUD_DEVICES,
      club: club?.link ?? null,
      waits: false,
    };
    if (until > Date.now())
      return S.pro(u, { ...base, link: null, paid: { until, code: await this.settle(u.id).catch(failed("grant")) } });
    const link = (await this.onSale()) ? await this.invoice(u).catch(failed("invoice")) : null;
    return S.pro(u, { ...base, link, waits: !link && (await this.store.waits(u.id)), paid: null });
  }

  /** Nobody pays for a model that has no money to answer with. */
  private async onSale(): Promise<boolean> {
    return ((await this.config.cloud.balance().catch(failed("balance"))) ?? 0) > 0;
  }

  /** One link serves everybody: who pays is told by the payment itself. */
  private async invoice(u: User): Promise<string> {
    const { stars } = this.config;
    const key = `invoice:${stars}:${u.lang}`;
    const saved = await this.store.get(key);
    if (saved) return saved;
    const [title, description] = copy[u.lang].pro.invoice;
    const url = await this.tg.call<string>("createInvoiceLink", {
      title,
      description,
      payload: `cloud:${stars}`,
      provider_token: "",
      currency: "XTR",
      prices: [{ label: title, amount: stars }],
      subscription_period: MONTH_S,
    });
    await this.store.set(key, url);
    return url;
  }

  /** Telegram waits ten seconds for this answer. */
  private async onCheckout(q: NonNullable<Update["pre_checkout_query"]>): Promise<void> {
    const c = copy[/^(ru|uk|be|kk)/.test(q.from.language_code ?? "ru") ? "ru" : "en"].pro;
    const { stars } = this.config;
    const fresh = q.currency === "XTR" && q.total_amount === stars && q.invoice_payload === `cloud:${stars}`;
    const [until, open] = await Promise.all([this.store.paidUntil(q.from.id), this.onSale()]);
    const no = !fresh ? c.changed : until > Date.now() ? c.already : !open ? c.closed : null;
    await this.tg.call("answerPreCheckoutQuery", {
      pre_checkout_query_id: q.id,
      ok: !no,
      ...(no && { error_message: no }),
    });
  }

  private async onPayment(u: User, p: TgPayment): Promise<void> {
    const ends = p.subscription_expiration_date ? p.subscription_expiration_date * 1000 : Date.now() + MONTH_S * 1000;
    // A day on top: the next payment may come a little late.
    const until = ends + DAY_MS;
    const fresh = await this.store.pay({
      charge: p.telegram_payment_charge_id,
      userId: u.id,
      stars: p.total_amount,
      until,
    });
    if (!fresh) return;
    await this.store.told(u.id);
    if (p.is_recurring && !p.is_first_recurring) return void (await this.settle(u.id).catch(failed("grant")));
    await this.stage.push(u, await this.proScreen(u));
  }

  /** Tells the cloud until when this person has paid. Safe to repeat; the cron repeats what failed. */
  private async settle(userId: number): Promise<string> {
    const until = await this.store.paidUntil(userId);
    const code = await this.config.cloud.grant(`telegram:${userId}`, until);
    await this.store.settled(userId, until);
    return code;
  }

  private async settleWaiting(): Promise<void> {
    for (const id of await this.store.unsettled()) {
      await this.settle(id);
      const u = await this.store.user(id);
      if (u && (await this.store.paidUntil(id)) > Date.now()) await this.stage.push(u, await this.proScreen(u));
    }
  }

  /** The Stars went back, by our word or Telegram's. */
  private async onRefunded(charge: string): Promise<void> {
    const userId = await this.store.refunded(charge);
    // What the cloud does not hear now the cron tells it later.
    if (userId !== null) await this.settle(userId).catch(failed("grant"));
  }

  /** `/gift 30`: a code for testers and friends. `/gift 30 12345`: a subscription
   *  for a person of this bot who paid another way, with the chat and all. */
  private async gift(u: User, days: number, to?: string): Promise<void> {
    const n = Math.min(Math.max(Math.round(days), 1), 3660);
    if (to !== undefined) {
      const person = Number.isSafeInteger(Number(to)) ? await this.store.user(Number(to)) : null;
      if (!person)
        return this.stage.show(
          u,
          S.ownerNote("Этот человек ещё не открывал бота. Формат: /gift 30 и номер в Telegram."),
        );
      const until = Math.max(await this.store.paidUntil(person.id), Date.now()) + n * DAY_MS;
      await this.store.pay({ charge: `gift:${crypto.randomUUID()}`, userId: person.id, stars: 0, until });
      await this.store.told(person.id);
      const reached =
        person.id === u.id || (await this.stage.push(person, await this.proScreen(person), { notify: true }));
      return this.stage.show(
        u,
        S.ownerNote(
          `Подписка открыта, дней: ${n}. ${reached ? "Код у человека в боте." : "Но человек остановил бота и код не увидел."}`,
        ),
      );
    }
    const code = await this.config.cloud
      .grant(`gift:${crypto.randomUUID()}`, Date.now() + n * DAY_MS)
      .catch(failed("gift"));
    await this.stage.show(
      u,
      code ? S.ownerNote(`Код Jarvis Cloud, дней: ${n}`, code) : S.ownerNote("Облако не ответило, код не создан."),
    );
  }

  /** `/refund 12345`: gives back the last payment of a person and ends their subscription. */
  private async refund(u: User, userId: number): Promise<void> {
    const last = Number.isSafeInteger(userId) ? await this.store.lastPayment(userId) : null;
    if (!last)
      return this.stage.show(u, S.ownerNote("У этого человека нет оплат. Формат: /refund и номер в Telegram."));
    const payment = { user_id: userId, telegram_payment_charge_id: last.charge_id };
    try {
      await this.tg.call("refundStarPayment", payment);
    } catch (e) {
      return this.stage.show(u, S.ownerNote(`Telegram не вернул звёзды: ${e instanceof Error ? e.message : e}`));
    }
    await this.onRefunded(last.charge_id);
    await this.tg.call("editUserStarSubscription", { ...payment, is_canceled: true }).catch(failed("cancel"));
    await this.stage.show(u, S.ownerNote(`Возвращено звёзд: ${last.stars}. Подписка отменена.`));
  }

  /** Sales are open again: those who asked hear about it. */
  private async tellWaiting(): Promise<void> {
    const ids = await this.store.waiting(PORTION);
    if (!ids.length || !(await this.onSale())) return;
    for (const id of ids) {
      // Forgotten first: better one message lost than the same one every five minutes.
      await this.store.told(id);
      const u = await this.store.user(id);
      if (u && !u.blocked) await this.stage.push(u, await this.proScreen(u), { notify: true }).catch(failed("waiting"));
    }
  }

  /** Once a day, while there is somebody to let down. */
  private async watchBalance(): Promise<void> {
    const { payers } = await this.store.stats();
    if (!payers) return;
    const left = await this.config.cloud.balance();
    if (left >= LOW_BALANCE) return;
    const today = new Date().toISOString().slice(0, 10);
    if ((await this.store.get("balance_told")) === today) return;
    if (await this.tellOwner(S.lowBalance(left, payers))) await this.store.set("balance_told", today);
  }

  /** False when the author is in the middle of writing: the caller tries again later. */
  private async tellOwner(screen: Screen): Promise<boolean> {
    const id = await this.owner();
    const me = id && (await this.store.user(id));
    if (!me || (me.mode !== "" && Date.now() - me.seen_at < OWNER_IDLE_MS)) return false;
    return this.stage.push(me, screen, { notify: true });
  }

  // --------------------------------------------------------- closed chat
  private async club(): Promise<Club | null> {
    const saved = await this.store.get("club");
    return saved ? (JSON.parse(saved) as Club) : null;
  }

  /** The author makes a private group, adds the bot and gives it two rights: that is the whole setup. */
  private async onGroup(m: NonNullable<Update["my_chat_member"]>): Promise<void> {
    const { chat, new_chat_member: me } = m;
    if (chat.type !== "group" && chat.type !== "supergroup") return;
    const club = await this.club();
    const ours = club?.id === chat.id;
    if (me.status === "left" || me.status === "kicked") {
      if (!ours) return;
      await this.store.set("club", "");
      return void (await this.tellOwner(
        S.ownerNote("Бота убрали из закрытого чата. Новых людей туда он больше не пустит."),
      ));
    }
    // The bot is nobody else's helper.
    if (!ours && m.from.id !== (await this.owner()))
      return void (await this.tg.call("leaveChat", { chat_id: chat.id }).catch(failed("leave")));
    const able = me.status === "administrator" && me.can_invite_users && me.can_restrict_members;
    if (ours && able) return;
    if (ours) await this.store.set("club", "");
    const note = chat.username
      ? "Эта группа открытая, в неё войдёт кто угодно. Сделай её частной и назначь бота администратором заново."
      : !able
        ? "Чтобы пускать в чат только подписчиков, боту нужны права администратора: «Добавление участников» и «Блокировка участников»."
        : club && !ours
          ? "Закрытый чат уже есть. Сначала убери бота из старого."
          : null;
    if (note) return void (await this.tellOwner(S.ownerNote(note)));
    await this.openClub(chat);
    await this.tellOwner(
      S.ownerNote("Закрытый чат подключён. Подписчики видят кнопку входа в боте, пускает и провожает их он сам."),
    );
  }

  private async openClub(chat: Pick<TgChat, "id">): Promise<void> {
    const { invite_link } = await this.tg.call<{ invite_link: string }>("createChatInviteLink", {
      chat_id: chat.id,
      name: "Jarvis Cloud",
      creates_join_request: true,
    });
    await this.store.set("club", JSON.stringify({ id: chat.id, link: invite_link } satisfies Club));
  }

  private async onMigration(from: number, to: number): Promise<void> {
    if ((await this.club())?.id !== from) return;
    await this.store.set("club", "");
    await this.openClub({ id: to });
  }

  private async onJoinRequest(r: NonNullable<Update["chat_join_request"]>): Promise<void> {
    if ((await this.club())?.id !== r.chat.id) return;
    const request = { chat_id: r.chat.id, user_id: r.from.id };
    if (r.from.id === (await this.owner())) return void (await this.tg.call("approveChatJoinRequest", request));
    if ((await this.store.paidUntil(r.from.id)) > Date.now()) {
      // Written down first: a member nobody remembers would stay for good.
      await this.store.joined(r.from.id);
      return void (await this.tg.call("approveChatJoinRequest", request));
    }
    await this.tg.call("declineChatJoinRequest", request);
    const u = await this.store.user(r.from.id);
    if (u) await this.stage.push(u, await this.proScreen(u));
  }

  /** Whose paid time is over leaves the chat and may come back after paying. */
  private async seeOff(): Promise<void> {
    const club = await this.club();
    if (!club) return;
    for (const id of await this.store.lapsed(PORTION)) {
      const who = { chat_id: club.id, user_id: id };
      try {
        await this.tg.call("banChatMember", who);
      } catch (e) {
        // 400: gone already, or an administrator now. Anything else is tried again in an hour.
        if ((e as { code?: number }).code !== 400) throw e;
      }
      await this.tg.call("unbanChatMember", { ...who, only_if_banned: true }).catch(failed("unban"));
      await this.store.left(id);
      const u = await this.store.user(id);
      if (u && !u.blocked) await this.stage.push(u, await this.proScreen(u)).catch(failed("see off"));
    }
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
    const [person, posts, until] = await Promise.all([
      this.store.user(x.user_id),
      this.store.thread(id),
      this.store.paidUntil(x.user_id),
    ]);
    await this.stage.show(u, S.ownerTicket({ ...x, paid: until > Date.now() }, person, posts, note), `reply:${id}`);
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
    await this.stage.show(u, S.castWrite(await this.store.stats(), text || null), "cast");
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
      case "pro":
        return show(await this.proScreen(u));
      case "wait":
        await this.store.wait(u.id);
        return show(await this.proScreen(u));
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
        return show(await this.adminScreen());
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
        return show(S.castWrite(await this.store.stats(), null), "cast");
      case "cast!": {
        const body = await this.store.get("cast_draft");
        if (body) {
          // Cleared first: a double tap must not send it twice.
          await this.store.set("cast_draft", "");
          await this.store.addCast(a === "club" ? "club" : "text", body);
        }
        return show(await this.adminScreen());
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
    const jobs: Promise<unknown>[] = [this.settleWaiting(), this.sendCast(), this.notifyOwner()];
    if (minute % 5 === 0) jobs.push(this.checkRelease());
    if (minute % 5 === 1) jobs.push(this.tellWaiting());
    if (minute === 7) jobs.push(this.store.forgetUsage());
    if (minute === 13) jobs.push(this.seeOff());
    if (minute % 30 === 23) jobs.push(this.watchBalance());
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
    const people = await this.store.audience(cast.after_id, CAST_BATCH, cast.kind === "club");
    const releases = cast.kind === "release" ? await readReleases(this.store) : [];
    const index = Math.max(
      releases.findIndex((r) => r.version === cast.body),
      0,
    );
    for (const person of people) {
      const screen =
        cast.kind === "release"
          ? S.news(person, releases, index, true)
          : S.castMessage(person, cast.body, cast.kind === "club");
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
