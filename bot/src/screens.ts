// Every screen as a pure function: state in, rich HTML and buttons out.
import { type Copy, copy, fill } from "./copy";
import { type Emoji, em } from "./emoji";
import type { Platform, Release } from "./releases";
import type { Post, Store, Ticket, Turn, User } from "./store";
import {
  type Attachment,
  type Button,
  btn,
  copyBtn,
  cut,
  details,
  esc,
  link,
  mdToHtml,
  quote,
  type Screen,
  table,
  when,
} from "./ui";

export const CHANNEL = "https://t.me/desk_voice";
const REPO_URL = "https://github.com/Sansay411/App_JarvisIsland";
const RELEASES_URL = `${REPO_URL}/releases`;
export type SkillTab = "fast" | "screen" | "day" | "more";
const TABS: SkillTab[] = ["fast", "screen", "day", "more"];
const KINDS = ["bug", "idea", "question", "love"] as const;

const t = (u: Pick<User, "lang">): Copy => copy[u.lang];
const KIND: Record<Ticket["kind"], Emoji> = { bug: "wrench", idea: "bulb", question: "ask", love: "heart" };
const homeRow = (c: Copy): Button[] => [btn(c.nav.home, "home")];
const stamp = (r: Release) => (r.date ? Date.parse(r.date) : Date.now());

export function home(u: User, o: { latest?: Release; unread: boolean; tickets: boolean; owner: boolean }): Screen {
  const c = t(u);
  const version = o.latest
    ? `<footer>${fill(c.home.version, { v: o.latest.version, d: when(stamp(o.latest), u.lang) })}</footer>`
    : "";
  return {
    scene: "home",
    html: `<h2>${em("bee")}${c.home.title}</h2><p>${c.home.lead}</p><p>${em("mic")}${c.home.ask}</p>${version}`,
    keys: [
      ...(o.unread ? [[btn(c.nav.ticketsNew, "tks", "success", "love")]] : []),
      [btn(c.nav.download, "dl", "primary")],
      [btn(c.nav.skills, "sk:fast", undefined, "star"), btn(c.nav.news, "news:0")],
      [btn(c.nav.pro, "pro", undefined, "crown")],
      [btn(c.nav.help, "help"), btn(c.nav.feedback, "fb")],
      ...(o.tickets && !o.unread ? [[btn(c.nav.tickets, "tks")]] : []),
      [btn(c.nav.settings, "set"), { text: c.nav.share, switch_inline_query: "", icon: "plane" }],
      ...(o.owner ? [[btn(c.nav.admin, "adm", undefined, "crown")]] : []),
    ],
  };
}

const ORDER: Platform[] = ["windows", "portable", "mac-arm", "mac-intel"];
export function download(u: User, latest?: Release): Screen {
  const c = t(u);
  const d = c.download;
  if (!latest) {
    return {
      scene: "download",
      html: `<h2>${em("box")}${c.nav.download}</h2><p>${d.down}</p>`,
      keys: [[link(d.github, `${RELEASES_URL}/latest`, "primary")], homeRow(c)],
    };
  }
  const have = ORDER.filter((p) => latest.files[p]);
  const size = (bytes: number | null) => (bytes ? `, ${Math.round(bytes / 1048576)} ${d.mb}` : "");
  const type = { windows: d.exe, portable: d.one, "mac-arm": d.dmg, "mac-intel": d.dmg };
  const rows = have.map((p) => [
    `${em(p === "portable" ? "box" : "laptop")}<b>${d.platforms[p][0]}</b>`,
    `${type[p]}${size(latest.files[p]?.size ?? null)}`,
  ]);
  const sums = have.flatMap((p) => {
    const sha = latest.files[p]?.sha256;
    return sha ? [`<p>${d.platforms[p][0]}<br><code>${sha}</code></p>`] : [];
  });
  const file = (p: Platform, style?: "primary") => {
    const f = latest.files[p];
    return f ? [link(d.platforms[p][1] ?? "", f.url, style)] : [];
  };
  return {
    scene: "download",
    html: [
      `<h2>${em("box")}${fill(d.title, { v: latest.version })}</h2><p>${d.lead}</p>`,
      table(d.head, rows),
      details(`${em("window")}${d.warnTitle}`, d.warn),
      sums.length ? details(`${em("check")}${d.shaTitle}`, sums.join("")) : "",
    ].join(""),
    keys: [
      file("windows", "primary"),
      file("portable"),
      [...file("mac-arm"), ...file("mac-intel")],
      [copyBtn(d.copy, `${RELEASES_URL}/latest`)],
      homeRow(c),
    ].filter((row) => row.length),
  };
}

/** Release notes, trimmed so the message stays far from Telegram's limits. */
function notesHtml(release: Release, more: string): string {
  let room = 9000;
  let blocks = 90;
  let whole = true;
  const parts: string[] = [];
  for (const [i, section] of release.notes.entries()) {
    const items: string[] = [];
    for (const item of section.items) {
      const text = cut(item.text, 420);
      if (room < text.length || blocks <= 0) {
        whole = false;
        break;
      }
      room -= text.length + item.lead.length;
      blocks -= 1;
      items.push(`<li>${item.lead ? `<b>${esc(item.lead)}</b> ` : ""}${esc(text)}</li>`);
    }
    if (!items.length) continue;
    const list = `<ul>${items.join("")}</ul>`;
    parts.push(section.title ? details(esc(section.title), list, i === 0) : list);
  }
  return parts.join("") + (whole ? "" : `<p><i>${more}</i></p>`);
}

export function news(u: User, releases: Release[], index: number, fresh = false): Screen {
  const c = t(u);
  const n = c.news;
  const at = Math.min(Math.max(index, 0), Math.max(releases.length - 1, 0));
  const r = releases[at];
  if (!r) return { ...download(u), scene: "news" };
  const pager = [
    ...(at > 0 ? [btn(n.newer, `news:${at - 1}`)] : []),
    ...(at < releases.length - 1 ? [btn(n.older, `news:${at + 1}`)] : []),
  ];
  const lang = u.lang === "en" ? `<p><i>${n.onlyRu}</i></p>` : "";
  return {
    scene: "news",
    html: `<h2>${em(fresh ? "bell" : "horn")}${fill(fresh ? n.fresh : n.title, { v: r.version })}</h2><p>${fill(n.from, { d: when(stamp(r), u.lang) })}</p>${lang}${notesHtml(r, n.more)}`,
    keys: [
      ...(at === 0 ? [[btn(c.nav.download, "dl", "primary")]] : []),
      ...(pager.length ? [pager] : []),
      [u.subscribed ? btn(n.unsubscribe, `sub:0:news:${at}`) : btn(n.subscribe, `sub:1:news:${at}`, "success")],
      [link(n.full, r.url), link(c.nav.channel, CHANNEL)],
      homeRow(c),
    ],
  };
}

const SKILL: Record<SkillTab, Emoji[]> = {
  fast: ["sound", "book", "window", "cursor", "pencil"],
  screen: ["cursor", "window", "book", "laptop"],
  day: ["timer", "bell", "list", "calendar"],
  more: ["bulb", "calendar", "laptop", "heart"],
};
export function skills(u: User, tab: SkillTab): Screen {
  const c = t(u);
  const s = c.skills;
  const rows = s.rows[tab].map(([say, does], i) => [`${em(SKILL[tab][i] ?? "star")}<b>${say}</b>`, does ?? ""]);
  const tabs = TABS.map((k) => btn(s.tabs[k], `sk:${k}`, k === tab ? "primary" : undefined));
  return {
    scene: "skills",
    html: `<h2>${em("star")}${s.title}</h2><p>${s.lead[tab]}</p>${table(s.head, rows)}<footer>${s.safe}</footer>`,
    keys: [tabs.slice(0, 2), tabs.slice(2), [btn(c.nav.download, "dl")], homeRow(c)],
  };
}

const HELP: Emoji[] = ["down", "mic", "window", "laptop", "heart", "plane", "box"];
export function help(u: User): Screen {
  const c = t(u);
  return {
    scene: "help",
    html: `<h2>${em("book")}${c.help.title}</h2><p>${c.help.lead}</p>${c.help.list.map(([q, a], i) => details(`${em(HELP[i] ?? "ask")}${q}`, a ?? "")).join("")}`,
    keys: [
      [btn(c.ask.title, "ask", "primary")],
      [btn(c.nav.feedback, "fb"), link(c.help.privacy, `${REPO_URL}/blob/main/PRIVACY.md`)],
      homeRow(c),
    ],
  };
}

// ---------------------------------------------------------------- letters
export function feedbackPick(u: User, note = ""): Screen {
  const c = t(u);
  const kinds = KINDS.map((k) => btn(c.feedback.kinds[k], `fb:${k}`));
  return {
    scene: "feedback",
    html: `<h2>${em("mail")}${c.feedback.title}</h2><p>${c.feedback.lead}</p><p><b>${note || c.feedback.pick}</b></p>`,
    keys: [kinds.slice(0, 2), kinds.slice(2), homeRow(c)],
  };
}

const filesOf = (posts: Post[]): Attachment[] =>
  posts.flatMap((p) => (p.file_id && p.file_kind ? [{ kind: p.file_kind, id: p.file_id }] : []));

export function feedbackWrite(u: User, kind: Ticket["kind"], draft: Post[], note = ""): Screen {
  const c = t(u);
  const f = c.feedback;
  const os = (id: "win" | "mac", name: string) => btn(name, `os:${id}:${kind}`, u.os === id ? "primary" : undefined);
  const text = draft
    .map((p) => p.text)
    .filter(Boolean)
    .join("\n\n");
  const files = filesOf(draft);
  const body = draft.length
    ? `<p><b>${f.draft}</b></p>${text ? quote(cut(text, 6000)) : ""}${files.length ? `<p>${fill(f.files, { n: files.length })}</p>` : ""}`
    : `<p>${f.hints[kind]}</p>`;
  return {
    scene: "feedback",
    html: `<h2>${em(KIND[kind])}${f.kinds[kind]}</h2>${body}<p>${em("pencil")}<i>${note || f.how}</i></p>`,
    keys: [
      ...(draft.length ? [[btn(f.send, `send:${kind}`, "success"), btn(f.clear, `clear:${kind}`, "danger")]] : []),
      ...(kind === "bug" || kind === "question" ? [[os("win", "Windows"), os("mac", "macOS")]] : []),
      [btn(f.other, "fb"), btn(c.nav.home, "home")],
    ],
  };
}

export function sent(u: User, id: number): Screen {
  const c = t(u);
  return {
    scene: "sent",
    html: `<h2>${em("plane")}${c.sent.title}</h2><p>${fill(c.sent.lead, { n: id })}</p>`,
    keys: [[btn(c.sent.more, `tk:${id}`, undefined, "pencil"), btn(c.nav.tickets, "tks")], homeRow(c)],
  };
}

export function tickets(u: User, list: Ticket[]): Screen {
  const c = t(u);
  const label = (x: Ticket) => fill(c.ticket.title, { kind: c.feedback.kinds[x.kind], n: x.id });
  return {
    scene: "tickets",
    html: `<h2>${em("list")}${c.tickets.title}</h2>${
      list.length
        ? table(
            c.tickets.head,
            list.map((x) => [`${em(KIND[x.kind])}<b>${label(x)}</b>`, c.tickets.status[x.status]]),
          )
        : `<p>${c.tickets.empty}</p>`
    }`,
    keys: [
      ...list.map((x) => [
        btn(label(x), `tk:${x.id}`, x.unread ? "success" : undefined, x.unread ? "love" : KIND[x.kind]),
      ]),
      [btn(c.nav.feedback, "fb", list.length ? undefined : "primary")],
      homeRow(c),
    ],
  };
}

const MARK: Record<Attachment["kind"], string> = {
  photo: "img",
  video: "video",
  animation: "video",
  document: "tg-document",
  audio: "audio",
  voice_note: "audio",
};
const LINK: Record<Attachment["kind"], string> = {
  photo: "photo",
  video: "video",
  animation: "video",
  document: "document",
  audio: "audio",
  voice_note: "audio",
};
/** An attachment as a block of its own; `render` in stage.ts adds the file itself. */
export function fileTag(file: Attachment, i: number): string {
  const src = `tg://${LINK[file.kind]}?id=f${i}`;
  return file.kind === "photo" ? `<img src="${src}"/>` : `<${MARK[file.kind]} src="${src}"></${MARK[file.kind]}>`;
}

function threadHtml(
  posts: Post[],
  names: { you: string; author: string },
  lang: User["lang"],
): { html: string; files: Attachment[] } {
  const files: Attachment[] = [];
  const html = posts
    .map((p) => {
      const who = p.owner ? names.author : names.you;
      let out = p.text ? quote(cut(p.text, 3000), `${esc(who)}, ${when(p.at, lang, "Dt")}`) : "";
      if (p.file_id && p.file_kind) {
        const file = { kind: p.file_kind, id: p.file_id };
        if (!p.text) out += `<p>${esc(who)}, ${when(p.at, lang, "Dt")}</p>`;
        out += fileTag(file, files.length);
        files.push(file);
      }
      return out;
    })
    .join("");
  return { html, files };
}

export function ticket(u: User, x: Ticket, posts: Post[], o: { push?: boolean; note?: string } = {}): Screen {
  const c = t(u);
  const k = c.ticket;
  const { html, files } = threadHtml(posts, { you: k.you, author: k.author }, u.lang);
  const name = fill(k.title, { kind: c.feedback.kinds[x.kind], n: x.id });
  const answered = x.status === "answered" && x.helped === null;
  return {
    scene: x.status === "open" ? "tickets" : "reply",
    html: `<h2>${em(o.push ? "love" : KIND[x.kind])}${o.push ? c.reply.title : name}</h2>${o.push ? `<p>${name}</p>` : ""}${html}<p><i>${o.note || (x.status === "closed" ? k.closed : k.write)}</i></p>`,
    files,
    keys: [
      ...(answered ? [[btn(k.helped, `ok:${x.id}`, "success"), btn(k.notHelped, `no:${x.id}`)]] : []),
      [btn(k.all, "tks"), btn(c.nav.home, "home")],
    ],
  };
}

// -------------------------------------------------------------- assistant
export function askHint(u: User, note = ""): Screen {
  const c = t(u);
  return {
    scene: "think",
    html: `<h2>${em("voice")}${c.ask.title}</h2><p>${note || c.ask.hint}</p>`,
    keys: [[btn(c.nav.help, "help"), btn(c.nav.feedback, "fb")], homeRow(c)],
  };
}

export function thinking(u: User, question: string | null): Screen {
  const c = t(u);
  return {
    scene: "think",
    html: `${question ? quote(cut(question, 600)) : ""}<h3>${em(question ? "gear" : "mic")}${question ? c.ask.thinking : c.ask.listening}…</h3>`,
    keys: [homeRow(c)],
  };
}

export function answer(u: User, turn: Turn, done: boolean): Screen {
  const c = t(u);
  return {
    scene: "think",
    html: `${quote(cut(turn.q, 600))}${mdToHtml(turn.a)}${done ? `<footer>${em("face")}${c.ask.note}</footer>` : ""}`,
    keys: done
      ? [
          [btn(c.ask.human, "human", "primary"), btn(c.nav.download, "dl")],
          [btn(c.ask.clear, "forget"), btn(c.nav.home, "home")],
        ]
      : [homeRow(c)],
  };
}

export function askFailed(u: User, note: string, question: string | null): Screen {
  const c = t(u);
  return {
    scene: "think",
    html: `${question ? quote(cut(question, 600)) : ""}<p>${em("face")}${note}</p>`,
    keys: [[btn(c.ask.human, question ? "human" : "fb:question", "primary")], homeRow(c)],
  };
}

// --------------------------------------------------------------- settings
export function settings(u: User): Screen {
  const c = t(u);
  const s = c.settings;
  return {
    scene: "settings",
    html: `<h2>${em("tune")}${s.title}</h2>${table([`${em("bell")}${s.news}`, `${em("chat")}${s.lang}`], [[u.subscribed ? s.on : s.off, s.langName]])}${details(`${em("list")}${s.data}`, s.dataText)}`,
    keys: [
      [u.subscribed ? btn(s.turnOff, "sub:0:set") : btn(s.turnOn, "sub:1:set", "success")],
      [btn(s.toLang, `lang:${u.lang === "ru" ? "en" : "ru"}`, undefined, "chat"), link(c.nav.source, REPO_URL)],
      [btn(s.wipe, "wipe")],
      homeRow(c),
    ],
  };
}

export function wipe(u: User): Screen {
  const s = t(u).settings;
  return {
    scene: "settings",
    html: `<h2>${s.wipeTitle}</h2><p>${s.wipeText}</p>`,
    keys: [[btn(s.wipeNo, "set"), btn(s.wipeYes, "wipe!", "danger")]],
  };
}

export function wiped(u: User): Screen {
  return { scene: "sent", html: `<p>${em("check")}${t(u).settings.wiped}</p>`, keys: [] };
}

// ----------------------------------------------------------- Jarvis Cloud
export interface ProState {
  stars: number;
  perDay: number;
  devices: number;
  /** Null: not on sale now. */
  link: string | null;
  /** The person will be told when it is. */
  waits: boolean;
  /** The way into the closed chat; null while the author has not made one. */
  club: string | null;
  /** `code` is null while the cloud has not answered yet. */
  paid: { until: number; code: string | null } | null;
}

export function pro(u: User, s: ProState): Screen {
  const c = t(u);
  const p = c.pro;
  const support = btn(p.support, "fb:question");
  if (s.paid) {
    const { until, code } = s.paid;
    const body = code ? `<p>${p.code}<br><code>${esc(code)}</code></p><p>${p.how}</p>` : `<p>${p.later}</p>`;
    return {
      scene: "sent",
      html: `<h2>${em("check")}${p.activeTitle}</h2><p>${fill(p.until, { d: when(until, u.lang) })}</p>${body}${details(p.termsTitle, p.terms)}`,
      keys: [
        ...(code ? [[copyBtn(p.copy, code)]] : []),
        ...(s.club ? [[link(p.enter, s.club, "primary")]] : []),
        [support],
        homeRow(c),
      ],
    };
  }
  // Only what there is now: the chat is not promised before it exists.
  const list = [...p.list, ...(s.club ? p.club : []), p.first]
    .map((x) => `<li>${fill(x, { n: s.perDay, d: s.devices })}</li>`)
    .join("");
  return {
    scene: "skills",
    html: `<h2>${em("crown")}${p.title}</h2><p>${p.lead}</p><ul>${list}</ul><p>${fill(p.price, { s: s.stars })}</p>${s.link ? "" : `<p><b>${s.waits ? p.waiting : p.down}</b></p>`}${details(p.termsTitle, p.terms)}<footer>${p.free}</footer>`,
    keys: [
      ...(s.link
        ? [[link(fill(p.buy, { s: s.stars }), s.link, "primary")]]
        : s.waits
          ? []
          : [[btn(p.wait, "wait", "primary", "bell")]]),
      [support],
      homeRow(c),
    ],
  };
}

const CLUB_SETUP =
  "<ol><li>Создай в Telegram частную группу.</li><li>Добавь в неё этого бота.</li><li>Назначь его администратором с правами «Добавление участников» и «Блокировка участников».</li></ol><p>Дальше бот сам пускает подписчиков и провожает тех, у кого подписка закончилась. Ранние сборки и новые модели выкладывай прямо туда.</p>";

/** A line for the author, after a command of theirs. */
export function ownerNote(text: string, code?: string): Screen {
  return {
    scene: "admin",
    html: `<p>${esc(text)}</p>${code ? `<p><code>${esc(code)}</code></p>` : ""}`,
    keys: [...(code ? [[copyBtn("Скопировать код", code)]] : []), [btn("Панель", "adm")]],
  };
}

const dollars = (n: number) => `$${n.toFixed(2)}`;
export function lowBalance(left: number, payers: number): Screen {
  return {
    scene: "admin",
    html: `<h2>${em("bell")}Пора пополнить DeepSeek</h2><p>Осталось ${dollars(left)}, подписчиков: ${payers}. Когда деньги закончатся, облако перестанет отвечать и тем, кто заплатил.</p>`,
    keys: [[link("Пополнить", "https://platform.deepseek.com/top_up", "primary")], [btn("Панель", "adm")]],
  };
}

// ------------------------------------------------- the author's own panel
export function admin(
  s: Awaited<ReturnType<Store["stats"]>>,
  cloud: { left: number | null; club: boolean } = { left: null, club: false },
): Screen {
  const { left, club } = cloud;
  const sales =
    left === null ? "облако не ответило" : left > 0 ? `открыта, на счету ${dollars(left)}` : "закрыта, на счету пусто";
  const rows = [
    ["Людей всего", s.people],
    ["Новых сегодня", s.today],
    ["Новых за неделю", s.week],
    ["Заходили за неделю", s.active],
    ["Подписаны на версии", s.subscribed],
    ["Остановили бота", s.blocked],
    ["Обращений всего", s.tickets],
    ["Ответ помог", s.helped],
    ["Вопросов к ИИ сегодня", s.asked],
    ["Продажа Jarvis Cloud", sales],
    ["Подписчиков Jarvis Cloud", s.payers],
    ["Ждут открытия продажи", s.waiting],
    ["В закрытом чате", club ? s.club : "чата нет"],
    ["Звёзд за 30 дней", s.stars],
  ].map(([a, b]) => [String(a), `<b>${b}</b>`]);
  return {
    scene: "admin",
    html: `<h2>${em("crown")}Панель автора</h2>${table(["Показатель", "Сейчас"], rows)}${club ? "" : details("Как открыть закрытый чат", CLUB_SETUP)}`,
    keys: [
      [btn(s.open ? `Ждут ответа: ${s.open}` : "Все отвечены", "inbox", s.open ? "success" : undefined)],
      [btn("Рассылка", "cast"), btn("Обновить", "adm", undefined, "gear")],
      [btn("На главную", "home")],
    ],
  };
}

export function inbox(list: Awaited<ReturnType<Store["inbox"]>>): Screen {
  const kinds = copy.ru.feedback.kinds;
  return {
    scene: "admin",
    html: `<h2>${em("mail")}Ждут ответа</h2>${list.length ? "<p>Сверху те, кто ждёт дольше.</p>" : "<p>Пусто, все получили ответ.</p>"}`,
    keys: [
      ...list.map((x) => [
        btn(
          cut(`№${x.id} ${kinds[x.kind]}, ${x.paid ? "подписчик " : ""}${x.name}: ${x.text || "вложение"}`, 60),
          `own:${x.id}`,
          undefined,
          x.paid ? "crown" : KIND[x.kind],
        ),
      ]),
      [btn("Панель", "adm"), btn("На главную", "home")],
    ],
  };
}

export function ownerTicket(
  x: Ticket & { paid?: number | boolean },
  person: User | null,
  posts: Post[],
  note = "",
): Screen {
  const c = copy.ru;
  const { html, files } = threadHtml(posts, { you: person?.name || "Человек", author: "Ты" }, "ru");
  const facts = [
    person
      ? `<a href="tg://user?id=${person.id}">${esc(person.name || "Без имени")}</a>${person.username ? ` @${esc(person.username)}` : ""}`
      : "Данные стёрты",
    x.paid ? "<b>подписчик Jarvis Cloud</b>" : "",
    { win: "Windows", mac: "macOS" }[x.os ?? ""] ?? "",
    person?.lang === "en" ? "пишет по-английски" : "",
    person?.blocked ? "остановил бота" : "",
    x.helped === 1 ? "ответ помог" : x.helped === 0 ? "ответ не помог" : "",
  ].filter(Boolean);
  return {
    scene: x.status === "open" ? "feedback" : "sent",
    html: `<h2>${em(KIND[x.kind])}${c.feedback.kinds[x.kind]} №${x.id}</h2><p>${facts.join(", ")}</p>${html}<p><i>${note || "Напиши ответ сюда, он сразу уйдёт человеку. Можно с фото, видео или файлом."}</i></p>`,
    files,
    keys: [
      x.status === "closed" ? [btn("Открыть снова", `open:${x.id}`)] : [btn("Закрыть без ответа", `close:${x.id}`)],
      [btn("Ждут ответа", "inbox"), btn("Панель", "adm")],
    ],
  };
}

export function castWrite(to: { subscribed: number; payers: number }, text: string | null): Screen {
  return {
    scene: "news",
    html: text
      ? `<h2>${em("horn")}Проверь рассылку</h2>${mdToHtml(text)}<p><i>Отменить после отправки нельзя.</i></p>`
      : `<h2>${em("horn")}Рассылка</h2><p>Напиши текст сюда. Перед отправкой выберешь, кому: всем, кто подписан на новости (${to.subscribed}), или подписчикам Jarvis Cloud (${to.payers}). Можно **жирный** и списки через дефис.</p>`,
    keys: [
      ...(text
        ? [
            [btn(`Всем: ${to.subscribed}`, "cast!", "success")],
            [btn(`Подписчикам Cloud: ${to.payers}`, "cast!:club", "success", "crown")],
            [btn("Стереть", "cast", "danger")],
          ]
        : []),
      [btn("Панель", "adm")],
    ],
  };
}

export function castMessage(u: User, text: string, club = false): Screen {
  const c = t(u);
  return {
    scene: "news",
    html: mdToHtml(text),
    keys: club
      ? [[btn(c.nav.pro, "pro", undefined, "crown"), btn(c.nav.home, "home")]]
      : [[btn(c.nav.news, "news:0"), btn(c.nav.home, "home")], [btn(c.news.unsubscribe, "sub:0:home")]],
  };
}
