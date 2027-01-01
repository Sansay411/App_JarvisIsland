import { describe, expect, it, vi } from "vitest";
import { setup } from "../src/setup";
import { Telegram } from "../src/telegram";
import { world } from "./fakes";

const DAY = 86_400_000;
const ends = () => Math.floor((Date.now() + 30 * DAY) / 1000);
const receipt = (charge: string, more = {}) => ({
  successful_payment: {
    currency: "XTR",
    total_amount: 400,
    invoice_payload: "cloud:400",
    telegram_payment_charge_id: charge,
    subscription_expiration_date: ends(),
    is_recurring: true,
    is_first_recurring: true,
    ...more,
  },
});
type World = Awaited<ReturnType<typeof world>>;
const shown = (w: World, id: number) =>
  w.tg
    .seen(id)
    .filter((m) => m.mine)
    .at(-1);
const owner = async (w: World) => {
  const p = w.person(7);
  await p.send("/start own_secret-code");
  return p;
};

describe("Jarvis Cloud for Stars", () => {
  it("offers a monthly subscription and makes the link once", async () => {
    const w = await world();
    const p = w.person(1);
    await p.send("/start");
    await p.press("pro");
    expect(p.screen.html).toContain("400 звёзд");
    expect(p.screen.keys.flat().some((k) => k.url?.includes("$invoice"))).toBe(true);
    await p.send("/terms");
    const links = w.tg.calls.filter((c) => c.method === "createInvoiceLink");
    expect(links).toHaveLength(1);
    expect(links[0]?.body).toMatchObject({ currency: "XTR", provider_token: "", subscription_period: 2592000 });
    expect(links[0]?.body.prices).toHaveLength(1);
  });

  it("gives the code after a payment and keeps the receipt", async () => {
    const w = await world();
    const p = w.person(1);
    await p.send("/start");
    expect(await p.checkout()).toMatchObject({ ok: true });
    await p.send(receipt("a"));
    expect(shown(w, 1)?.html).toContain("<code>JV-telegram:1</code>");
    expect(w.tg.seen(1).filter((m) => !m.mine)).toHaveLength(1);
    // Until the paid day and one more, for a late renewal.
    expect(w.cloud.plans.get("telegram:1")).toBeGreaterThan(Date.now() + 30 * DAY);
    expect((await w.store.stats()).payers).toBe(1);
    expect((await w.store.stats()).stars).toBe(400);
  });

  it("does not take money twice or at an old price", async () => {
    const w = await world();
    const p = w.person(1);
    expect(await p.checkout(300)).toMatchObject({ ok: false });
    await p.send(receipt("a"));
    expect(await p.checkout()).toMatchObject({ ok: false, error_message: "Подписка уже оформлена." });
    await p.send(receipt("a"));
    expect((await w.store.stats()).stars).toBe(400);
  });

  it("renews in silence", async () => {
    const w = await world();
    const p = w.person(1);
    await p.send(receipt("a"));
    const screens = w.tg.calls.filter((c) => c.method === "sendRichMessage").length;
    const later = Math.floor((Date.now() + 60 * DAY) / 1000);
    await p.send(receipt("b", { is_first_recurring: false, subscription_expiration_date: later }));
    expect(w.tg.calls.filter((c) => c.method === "sendRichMessage")).toHaveLength(screens);
    expect(w.cloud.plans.get("telegram:1")).toBe(later * 1000 + DAY);
  });

  it("never loses a payment when the cloud is down", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const w = await world();
    const p = w.person(1);
    w.cloud.down = true;
    await p.send(receipt("a"));
    expect(shown(w, 1)?.html).toContain("Код появится здесь");
    await w.bot.tick(1);
    expect(w.cloud.plans.size).toBe(0);
    w.cloud.down = false;
    await w.bot.tick(2);
    expect(shown(w, 1)?.html).toContain("<code>JV-telegram:1</code>");
    expect(await w.store.unsettled()).toEqual([]);
    vi.restoreAllMocks();
  });

  it("lets only the author give codes and money back", async () => {
    const w = await world();
    const me = await owner(w);
    const p = w.person(1);
    await p.send(receipt("a"));
    await p.send("/gift 30");
    await p.send("/refund 1");
    expect([...w.cloud.plans.keys()]).toEqual(["telegram:1"]);
    expect(w.tg.calls.some((c) => c.method === "refundStarPayment")).toBe(false);

    await me.send("/gift 90");
    expect(me.screen.html).toContain("<code>JV-gift:");
    await me.send("/refund 1");
    expect(w.tg.calls.find((c) => c.method === "refundStarPayment")?.body).toEqual({
      user_id: 1,
      telegram_payment_charge_id: "a",
    });
    expect(w.cloud.plans.get("telegram:1")).toBe(0);
    await me.send("/refund 1");
    expect(w.tg.calls.filter((c) => c.method === "refundStarPayment")).toHaveLength(1);
  });

  it("keeps payment records when a person erases their data", async () => {
    const w = await world();
    const p = w.person(1);
    await p.send(receipt("a"));
    await w.store.erase(1);
    expect(await w.store.lastPayment(1)).toMatchObject({ charge_id: "a" });
  });

  it("sells nothing while the model has no money, and tells those who wait", async () => {
    vi.spyOn(console, "error").mockImplementation(() => {});
    const w = await world();
    const p = w.person(1);
    w.cloud.left = 0;
    await p.send("/pro");
    expect(p.screen.html).toContain("Продажа сейчас закрыта");
    expect(p.screen.keys.flat().some((k) => k.url?.includes("$invoice"))).toBe(false);
    // An old link still opens the payment window.
    expect(await p.checkout()).toMatchObject({ ok: false, error_message: expect.stringContaining("не списаны") });
    await p.press("wait");
    expect(p.screen.html).toContain("Напишу сюда");
    await w.bot.tick(1);
    expect(p.screen.loud).toBe(false);
    w.cloud.down = true;
    expect(await p.checkout()).toMatchObject({ ok: false });
    w.cloud.down = false;
    w.cloud.left = 10;
    await w.bot.tick(1);
    expect(p.screen.loud).toBe(true);
    expect(p.screen.keys.flat().some((k) => k.url?.includes("$invoice"))).toBe(true);
    expect(await w.store.waiting(10)).toEqual([]);
    vi.restoreAllMocks();
  });

  it("warns the author once a day before the money is out", async () => {
    const w = await world();
    const me = await owner(w);
    w.cloud.left = 1.5;
    await w.bot.tick(23);
    expect(me.screen.html).not.toContain("пополнить");
    await w.person(1).send(receipt("a"));
    await w.bot.tick(23);
    expect(me.screen.html).toContain("Осталось $1.50, подписчиков: 1");
    await me.press("adm");
    await w.bot.tick(53);
    expect(me.screen.html).toContain("открыта, на счету $1.50");
  });

  it("closes the access when Telegram itself takes the Stars back", async () => {
    const w = await world();
    const p = w.person(1);
    await p.send(receipt("a"));
    await p.send({ refunded_payment: { telegram_payment_charge_id: "a" } });
    expect(w.cloud.plans.get("telegram:1")).toBe(0);
    await p.send({ refunded_payment: { telegram_payment_charge_id: "stranger" } });
  });

  it("opens a subscription by hand for a person who paid another way", async () => {
    const w = await world();
    const me = await owner(w);
    await me.send("/gift 30 1");
    expect(me.screen.html).toContain("ещё не открывал");
    await w.person(1).send("/start");
    await me.send("/gift 30 1");
    expect(w.person(1).screen.html).toContain("<code>JV-telegram:1</code>");
    expect(await w.store.paidUntil(1)).toBeGreaterThan(Date.now() + 29 * DAY);
    // There are no Stars to give back.
    await me.send("/refund 1");
    expect(w.tg.calls.some((c) => c.method === "refundStarPayment")).toBe(false);
  });

  it("puts letters of subscribers first", async () => {
    const w = await world();
    const me = await owner(w);
    for (const id of [1, 2]) {
      const p = w.person(id);
      if (id === 2) await p.send(receipt("a"));
      await p.send("/feedback");
      await p.press("fb:idea");
      await p.send(`идея ${id}`);
      await p.press("send:idea");
    }
    await me.send("/start");
    expect((await w.store.inbox()).map((t) => t.user_id)).toEqual([2, 1]);
  });

  it("mails only subscribers when the author says so", async () => {
    const w = await world();
    const me = await owner(w);
    await w.person(1).send("/start");
    await w.person(2).send(receipt("a"));
    await me.press("adm").catch(() => me.send("/admin"));
    await me.press("cast");
    await me.send("Новая сборка в чате");
    await me.press("cast!:club");
    await w.bot.tick(4);
    expect(shown(w, 2)?.html).toContain("Новая сборка");
    expect(shown(w, 1)?.html).not.toContain("Новая сборка");
  });
});

describe("the closed chat", () => {
  const admin = { status: "administrator", can_invite_users: true, can_restrict_members: true };
  const did = (w: World, method: string) => w.tg.calls.filter((c) => c.method === method).map((c) => c.body);

  it("is set up by the author alone", async () => {
    const w = await world();
    const me = await owner(w);
    await w.group(1, admin, { id: -5 });
    expect(did(w, "leaveChat")).toEqual([{ chat_id: -5 }]);
    await w.group(7, { status: "member" });
    expect(me.screen.html).toContain("нужны права");
    await w.group(7, admin, { username: "open_group" });
    expect(me.screen.html).toContain("открытая");
    expect(await w.store.get("club")).toBeNull();
    await w.group(7, admin);
    expect(me.screen.html).toContain("чат подключён");
    await w.group(7, admin, { id: -200 });
    expect(me.screen.html).toContain("уже есть");
    expect(did(w, "createChatInviteLink")).toEqual([
      { chat_id: -100, name: "Jarvis Cloud", creates_join_request: true },
    ]);
    // A channel where the bot already helps is left alone.
    await w.group(7, admin, { id: -300, type: "channel" });
    expect(JSON.parse((await w.store.get("club")) ?? "{}").id).toBe(-100);
  });

  it("lets in those who have paid and nobody else", async () => {
    const w = await world();
    await owner(w);
    const [payer, guest] = [w.person(1), w.person(2)];
    await guest.send("/pro");
    expect(guest.screen.html).not.toContain("Закрытый чат");
    await w.group(7, admin);
    await guest.send("/pro");
    expect(guest.screen.html).toContain("Закрытый чат");
    expect(JSON.stringify(guest.screen.keys)).not.toContain("+club");
    await payer.send(receipt("a"));
    expect(JSON.stringify(shown(w, 1)?.keys)).toContain("https://t.me/+club-100");
    await w.knock(1);
    await w.knock(2);
    await w.knock(3);
    await w.knock(1, -999);
    expect(did(w, "approveChatJoinRequest")).toEqual([{ chat_id: -100, user_id: 1 }]);
    expect(did(w, "declineChatJoinRequest").map((b) => b.user_id)).toEqual([2, 3]);
  });

  it("sees off those whose time is over, and only those", async () => {
    const w = await world();
    const me = await owner(w);
    await w.group(7, admin);
    for (const id of [1, 2]) {
      await w.person(id).send(receipt(`c${id}`));
      await w.knock(id);
    }
    await w.bot.tick(13);
    expect(did(w, "banChatMember")).toEqual([]);
    await me.send("/refund 1");
    await w.bot.tick(13);
    await w.bot.tick(13);
    expect(did(w, "banChatMember")).toEqual([{ chat_id: -100, user_id: 1 }]);
    expect(did(w, "unbanChatMember")).toEqual([{ chat_id: -100, user_id: 1, only_if_banned: true }]);
  });

  it("follows the group to its new number and forgets it when removed", async () => {
    const w = await world();
    const me = await owner(w);
    await w.group(7, admin, { id: -1, type: "group" });
    await w.bot.handle({
      update_id: 999,
      message: { message_id: 1, date: 1, chat: { id: -1, type: "group" }, migrate_to_chat_id: -100 },
    });
    expect(JSON.parse((await w.store.get("club")) ?? "{}").id).toBe(-100);
    await w.group(1, { status: "kicked" });
    expect(await w.store.get("club")).toBe("");
    expect(me.screen.html).toContain("убрали");
  });
});

describe("setup", () => {
  it("tells Telegram about the bot once, and again after a new token", async () => {
    const { tg, store } = await world();
    const api = new Telegram("TOKEN", tg.fetch as typeof fetch);
    const env = { origin: "https://bot.example", token: "1:aaa", secret: "hook" };
    const hooks = () => tg.calls.filter((c) => c.method === "setWebhook");
    expect(await setup(api, store, env)).toBe(true);
    expect(await setup(api, store, env)).toBe(false);
    expect(hooks()).toHaveLength(1);
    expect(hooks()[0]?.body).toMatchObject({
      url: "https://bot.example/hook",
      allowed_updates: expect.arrayContaining(["pre_checkout_query", "chat_join_request"]),
    });
    expect(await store.get("setup")).not.toContain("aaa");
    expect(await setup(api, store, { ...env, token: "1:bbb" })).toBe(true);
  });
});
