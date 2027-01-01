// The bot tells Telegram about itself: its commands, settings and webhook. The
// cron does it once after a deploy that changed any of this, and after a new
// token or hook secret, so neither of them ever has to leave the Worker.
import type { Store } from "./store";
import type { Json, Telegram } from "./telegram";

const commands = {
  ru: {
    start: "Открыть главный экран",
    ask: "Спросить про Джарвиса",
    download: "Скачать для Windows и macOS",
    news: "Что нового в последних версиях",
    skills: "Что умеет Джарвис",
    help: "Быстрые ответы",
    feedback: "Написать автору",
    tickets: "Мои обращения",
    settings: "Язык и уведомления",
    pro: "Подписка Jarvis Cloud",
    terms: "Условия подписки",
    paysupport: "Вопрос об оплате",
  },
  en: {
    start: "Open the main screen",
    ask: "Ask about Jarvis",
    download: "Download for Windows and macOS",
    news: "What is new in recent versions",
    skills: "What Jarvis can do",
    help: "Quick answers",
    feedback: "Write to the author",
    tickets: "My messages",
    settings: "Language and notifications",
    pro: "Jarvis Cloud subscription",
    terms: "Subscription terms",
    paysupport: "Payment question",
  },
};
const list = (lang: keyof typeof commands) =>
  Object.entries(commands[lang]).map(([command, description]) => ({ command, description }));

const calls = (origin: string, secret: string): [string, Json][] => [
  ["setMyCommands", { commands: list("ru") }],
  ["setMyCommands", { commands: list("ru"), language_code: "ru" }],
  ["setMyCommands", { commands: list("en"), language_code: "en" }],
  [
    "setMySettings",
    {
      supports_inline_queries: true,
      inline_query_placeholder: "Поделиться Джарвисом",
      // The closed chat of subscribers. The bot leaves every group its author did not add it to.
      can_join_groups: true,
    },
  ],
  [
    "setWebhook",
    {
      url: `${origin}/hook`,
      secret_token: secret,
      allowed_updates: [
        "message",
        "callback_query",
        "inline_query",
        "my_chat_member",
        "pre_checkout_query",
        "chat_join_request",
      ],
      max_connections: 100,
    },
  ],
];

export async function setup(
  tg: Telegram,
  store: Store,
  { origin, token, secret }: { origin: string; token: string; secret: string },
): Promise<boolean> {
  const todo = calls(origin, secret);
  // Only a digest is kept: the token and the secret can't be read out of it.
  const bytes = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(JSON.stringify([token, todo])));
  const mark = [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("");
  if ((await store.get("setup")) === mark) return false;
  for (const [method, body] of todo) await tg.call(method, body);
  await store.set("setup", mark);
  return true;
}
