import { describe, expect, it, vi } from "vitest";
import { sse, world } from "./fakes";

const START = "/start";

describe("one message in the chat", () => {
  it("stays the only one through the whole tour", async () => {
    const { person, tg } = await world();
    const p = person(1);
    await p.send(START);
    const id = p.screen.id;
    for (const data of [
      "dl",
      "home",
      "sk:fast",
      "sk:screen",
      "sk:day",
      "sk:more",
      "home",
      "news:0",
      "news:1",
      "news:0",
      "home",
      "help",
      "ask",
      "home",
      "fb",
      "fb:idea",
      "fb",
      "fb:bug",
      "os:mac:bug",
      "home",
      "set",
      "lang:en",
      "sub:1:set",
      "home",
    ]) {
      await p.press(data);
      expect(p.screen.id, data).toBe(id);
    }
    for (const command of [
      "/download",
      "/news",
      "/skills",
      "/help",
      "/feedback",
      "/ask",
      "/tickets",
      "/settings",
      "/whatever",
    ]) {
      await p.send(command);
      expect(p.screen.id, command).toBe(id);
    }
    // Nothing but the first screen was ever sent, and it made no sound.
    expect(tg.calls.filter((c) => c.method === "sendRichMessage")).toHaveLength(1);
    expect(p.screen.loud).toBe(false);
  });

  it("starts over below the old screen, without leaving it behind", async () => {
    const { person } = await world();
    const p = person(1);
    await p.send(START);
    const first = p.screen.id;
    await p.send(START);
    expect(p.screen.id).toBeGreaterThan(first);
  });

  it("shrinks a screen that is too old to delete", async () => {
    const { person, tg } = await world();
    const p = person(1);
    await p.send(START);
    const old = p.screen.id;
    tg.refuse = (m, b) =>
      m === "deleteMessage" && b.message_id === old ? "Bad Request: message can't be deleted for everyone" : undefined;
    await p.send(START);
    const [a, b] = tg.seen(1);
    expect(a?.keys).toEqual([]);
    expect(b?.keys.length).toBeGreaterThan(3);
  });

  it("comes back when the person cleared the chat", async () => {
    const { person, tg } = await world();
    const p = person(1);
    await p.send(START);
    tg.chat(1).clear();
    await p.send("/download");
    expect(p.screen.html).toContain("0.14.0");
    await p.forge("home", 5, 0);
    expect(p.screen.html).toContain("на связи");
  });

  it("opens a section from a deep link", async () => {
    const { person } = await world();
    const p = person(1);
    await p.send("/start download");
    expect(p.screen.html).toContain("Скачать Джарвис 0.14.0");
  });

  it("survives a refused animation", async () => {
    const { person, tg } = await world();
    tg.refuse = (_m, b) => (b.rich_message?.media ? "Bad Request: failed to get HTTP URL content" : undefined);
    const p = person(1);
    await p.send(START);
    expect(p.screen.html).not.toContain("<video");
  });

  it("uploads an animation once and then uses Telegram's copy", async () => {
    const { person, tg } = await world();
    const p = person(1);
    await p.send(START);
    await p.press("dl");
    await p.press("home");
    const media = tg.calls.filter((c) => c.body.rich_message).map((c) => c.body.rich_message.media[0].media.media);
    expect(media[0]).toMatch(/^https:\/\/bot\.test\/gif\/home-/);
    expect(media[2]).toBe("saved-gif");
  });

  it("marks people who stopped the bot", async () => {
    const { person, tg, store } = await world();
    tg.refuse = () => "Forbidden: bot was blocked by the user";
    await person(1).send(START);
    expect((await store.user(1))?.blocked).toBe(1);
  });
});

describe("fast tapping", () => {
  it("an edit cancelled by the next one neither sends a new message nor costs the emoji", async () => {
    const { person, tg, store } = await world();
    const p = person(1);
    await p.send(START);
    const id = p.screen.id;
    tg.refuse = (m) => (m === "editMessageText" ? "Bad Request: canceled by new edit message request" : undefined);
    await p.press("help");
    tg.refuse = () => undefined;
    await p.press("dl");
    expect(p.screen.id).toBe(id);
    expect(tg.calls.filter((c) => c.method === "sendRichMessage")).toHaveLength(1);
    expect(await store.get("emoji_refused")).toBeNull();
  });
});

describe("letters", () => {
  async function withOwner() {
    const w = await world();
    const owner = w.person(900);
    await owner.send("/start own_secret-code");
    await owner.press("home");
    return { ...w, owner };
  }

  it("goes to the author and the answer comes back with a sound", async () => {
    const { person, owner, tg } = await withOwner();
    const p = person(1);
    await p.send(START);
    await p.press("fb");
    await p.press("fb:bug");
    await p.press("os:win:bug");
    await p.send("Остров <пропал> & не вернулся");
    await p.send({ photo: [{ file_id: "small" }, { file_id: "big" }], caption: "вот снимок" });
    expect(p.screen.html).toContain("Остров &lt;пропал&gt; &amp; не вернулся");
    expect(p.screen.html).toContain("Вложений: 1");
    await p.press("send:bug");
    expect(p.screen.html).toContain("№1");

    expect(owner.screen.loud).toBe(true);
    expect(owner.screen.html).toContain("Windows");
    expect(tg.calls.at(-2)?.body.rich_message.media).toContainEqual({
      id: "f0",
      media: { type: "photo", media: "big" },
    });

    await owner.send("Исправлено в следующей версии");
    expect(owner.screen.html).toContain("Ответ доставлен");
    expect(p.screen.loud).toBe(true);
    expect(p.screen.html).toContain("Исправлено в следующей версии");

    // Typing right under the answer continues the same letter.
    await p.send("Спасибо, жду");
    await p.press("home");
    await owner.press("inbox");
    await owner.press("own:1");
    expect(owner.screen.html).toContain("Спасибо, жду");
    await owner.send("Готово, проверь");
    await p.press("ok:1");
    expect(p.screen.html).toContain("Рад, что помогло");
  });

  it("shows an unread answer on the home screen until it is opened", async () => {
    const { person, owner, store } = await withOwner();
    const p = person(1);
    await p.send(START);
    await p.send({ document: { file_id: "log" } });
    await p.press("send:bug");
    await owner.send("Смотрю");
    expect((await store.ticket(1))?.unread).toBe(1);
    await p.press("home");
    expect(p.screen.keys[0]?.[0]?.text).toBe("Пришёл ответ");
    await p.press("tks");
    await p.press("tk:1");
    await p.press("home");
    expect(p.screen.keys[0]?.[0]?.text).toBe("Скачать бесплатно");
  });

  it("does not send twice on a double tap", async () => {
    const { person, store } = await withOwner();
    const p = person(1);
    await p.send(START);
    await p.press("fb");
    await p.press("fb:idea");
    await p.send("Тёмная тема");
    await Promise.all([p.press("send:idea"), p.press("send:idea")]);
    expect((await store.stats()).tickets).toBe(1);
  });

  it("does not pull the author out of an answer, and catches up later", async () => {
    const { person, owner, bot, store } = await withOwner();
    for (const id of [1, 2]) {
      const p = person(id);
      await p.send(START);
      await p.press("fb");
      await p.press("fb:question");
      await p.send(`Вопрос ${id}`);
      await p.press("send:question");
    }
    expect(owner.screen.html).toContain("Вопрос 1");
    const later = Date.now() + 10 * 60_000;
    vi.spyOn(Date, "now").mockReturnValue(later);
    await bot.tick(3);
    vi.restoreAllMocks();
    expect(owner.screen.html).toContain("Ждут ответа");
    expect((await store.user(900))?.mode).toBe("");
  });

  it("keeps other people's letters and the panel closed", async () => {
    const { person, owner } = await withOwner();
    const a = person(1);
    await a.send(START);
    await a.press("fb");
    await a.press("fb:idea");
    await a.send("Личное письмо");
    await a.press("send:idea");
    const b = person(2);
    await b.send(START);
    for (const data of ["tk:1", "ok:1", "own:1", "adm", "inbox", "cast", "cast!", "close:1"]) {
      await b.forge(data);
      expect(b.screen.html, data).not.toMatch(/Личное письмо|Панель автора|Ждут ответа|Рассылка/);
    }
    await b.send("/start own_secret-code");
    await b.send("/admin");
    expect(b.screen.html).toContain("на связи");
    await owner.send("/admin");
    expect(owner.screen.html).toContain("Панель автора");
  });

  it("limits letters per day", async () => {
    const { person } = await world();
    const p = person(1);
    await p.send(START);
    for (let i = 0; i <= 10; i++) {
      await p.send("/feedback");
      await p.press("fb:idea");
      await p.send(`Идея ${i}`);
      await p.press("send:idea");
    }
    expect(p.screen.html).toContain("На сегодня писем достаточно");
  });
});

describe("assistant", () => {
  it("answers in the same message and remembers the talk", async () => {
    const run = vi.fn(async (_model: string, _input: Record<string, unknown>) =>
      sse("Открой **Настройки**", ", раздел «Модель».\n- шаг <раз>"),
    );
    const { person } = await world({ run });
    const p = person(1);
    await p.send(START);
    const id = p.screen.id;
    await p.send("Как сменить модель?");
    expect(p.screen.id).toBe(id);
    expect(p.screen.html).toContain("<b>Настройки</b>, раздел «Модель».");
    expect(p.screen.html).toContain("<li>шаг &lt;раз&gt;</li>");
    await p.send("А ключ?");
    const messages = run.mock.calls[1]?.[1].messages as { role: string; content: string }[];
    expect(messages.map((m) => m.role)).toEqual(["system", "user", "assistant", "user"]);
    await p.press("human");
    expect(p.screen.html).toContain("А ключ?");
    expect(p.screen.keys.flat().some((k) => k.callback_data === "send:question")).toBe(true);
  });

  it("never paints over a screen the person moved to", async () => {
    let release = () => {};
    const gate = new Promise<void>((done) => {
      release = done;
    });
    const { person } = await world({
      run: async () => {
        await gate;
        return sse("Поздний ответ");
      },
    });
    const p = person(1);
    await p.send(START);
    const asked = p.send("Вопрос");
    await vi.waitFor(() => expect(p.screen.html).toContain("Думаю"));
    await p.press("home");
    release();
    await asked;
    expect(p.screen.html).toContain("на связи");
  });

  it("understands voice, and says so when it can't", async () => {
    const { person } = await world({
      run: async (model) => (model.includes("whisper") ? { text: "Сколько стоит?" } : sse("Бесплатно.")),
    });
    const p = person(1);
    await p.send(START);
    await p.send({ voice: { file_id: "v", duration: 4 } });
    expect(p.screen.html).toContain("Сколько стоит?");
    expect(p.screen.html).toContain("Бесплатно.");
    await p.send({ voice: { file_id: "v", duration: 400 } });
    expect(p.screen.html).toContain("Скажи короче");
  });

  it("offers a human when the model fails or the limit is over", async () => {
    const { person } = await world({
      run: async () => {
        throw new Error("down");
      },
    });
    const p = person(1);
    await p.send(START);
    await p.send("Раз");
    expect(p.screen.html).toContain("не получилось ответить");
    await p.send("Два");
    await p.send("Три");
    await p.send("Четыре");
    expect(p.screen.html).toContain("закончились");
    await p.press("human");
    expect(p.screen.html).toContain("Четыре");
  });
});

describe("limits", () => {
  it("someone over their own limit does not use up everybody's", async () => {
    const { store } = await world();
    const ask = (id: string) =>
      store.spend("ask", [
        [id, 2],
        ["all", 3],
      ]);
    expect([await ask("1"), await ask("1"), await ask("1"), await ask("1")]).toEqual([true, true, false, false]);
    expect([await ask("2"), await ask("2")]).toEqual([true, false]);
  });
});

describe("mailings", () => {
  it("tells subscribers about a release once, replacing their screen", async () => {
    const { person, bot, store } = await world();
    const [a, b] = [person(1), person(2)];
    for (const p of [a, b]) await p.send(START);
    await a.press("set");
    await a.press("sub:1:set");
    await store.addCast("release", "0.14.0");
    await bot.sendCast();
    await bot.sendCast();
    expect(a.screen.html).toContain("Вышла версия 0.14.0");
    expect(a.screen.loud).toBe(true);
    expect(b.screen.html).toContain("на связи");
    expect(await store.nextCast()).toBeNull();
  });

  it("sends the author's text after a check, once", async () => {
    const { person, bot, store } = await world();
    const owner = person(900);
    await owner.send("/start own_secret-code");
    const p = person(1);
    await p.send(START);
    await p.press("set");
    await p.press("sub:1:set");
    await owner.press("cast");
    await owner.send("Всем **привет**");
    expect(owner.screen.html).toContain("<b>привет</b>");
    await owner.press("cast!");
    await bot.sendCast();
    expect(p.screen.html).toContain("<b>привет</b>");
    await owner.forge("cast!");
    expect(await store.nextCast()).toBeNull();
  });
});

describe("data", () => {
  it("is erased on request, completely", async () => {
    const { person, store } = await world();
    const p = person(1);
    await p.send(START);
    await p.send({ document: { file_id: "log" }, caption: "журнал" });
    await p.press("send:bug");
    await p.press("home");
    await p.press("set");
    await p.press("wipe");
    await p.press("wipe!");
    expect(p.screen.keys).toEqual([]);
    expect(await store.user(1)).toBeNull();
    expect((await store.stats()).tickets).toBe(0);
    expect(await store.thread(1)).toEqual([]);
  });
});

describe("emoji", () => {
  it("nothing extra ever appears in the author's chat", async () => {
    const { person, tg, bot } = await world();
    const owner = person(900);
    await owner.send("/start own_secret-code");
    for (let minute = 0; minute < 12; minute++) await bot.tick(minute);
    expect(owner.screen.html).toContain("Панель автора");
    expect(tg.calls.filter((c) => c.method.startsWith("send"))).toHaveLength(1);
  });

  it("come from a set made once in the author's name, in texts and on buttons", async () => {
    const { person, tg } = await world();
    const p = person(1);
    await p.send(START);
    expect(p.screen.html).not.toContain("tg-emoji");
    const owner = person(900);
    await owner.send("/start own_secret-code");
    const made = tg.calls.filter((c) => c.method === "createNewStickerSet");
    expect(made).toHaveLength(1);
    expect(made[0]?.body).toMatchObject({
      user_id: "900",
      name: "jarvis_by_desk_voice_bot",
      sticker_type: "custom_emoji",
    });
    expect(owner.screen.html).toContain('<tg-emoji emoji-id="id-crown">');
    await p.press("dl");
    expect(p.screen.html).toContain('<tg-emoji emoji-id="id-box">');
    expect(p.screen.keys[0]?.[0]).toMatchObject({ icon_custom_emoji_id: "id-box" });
    expect(JSON.stringify(p.screen.keys)).not.toContain('"icon"');
  });

  it("never cost the person a screen", async () => {
    const { person, tg } = await world();
    const owner = person(900);
    await owner.send("/start own_secret-code");
    tg.refuse = (_m, b) =>
      JSON.stringify(b).includes("icon_custom_emoji_id") ? "Bad Request: DOCUMENT_INVALID" : undefined;
    await owner.press("home");
    expect(owner.screen.html).toContain("на связи");
    expect(owner.screen.html).not.toContain("tg-emoji");
    // One refusal must not switch them off anywhere else.
    tg.refuse = () => undefined;
    await owner.press("help");
    expect(owner.screen.html).toContain("tg-emoji");
    expect(JSON.stringify(owner.screen.keys)).toContain("icon_custom_emoji_id");
  });
});

describe("inline", () => {
  it("offers a card to share", async () => {
    const { bot, tg } = await world();
    await bot.handle({
      update_id: 1,
      inline_query: { id: "i", from: { id: 5, first_name: "A", language_code: "en" }, query: "" },
    });
    const { results } = tg.calls.at(-1)?.body ?? {};
    expect(results.map((r: { id: string }) => r.id)).toEqual(["share", "latest"]);
  });
});
