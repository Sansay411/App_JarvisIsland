// Points Telegram at the Worker and fills in commands and settings.
// BOT_TOKEN and HOOK_SECRET come from the environment and are never printed:
//   BOT_TOKEN=… HOOK_SECRET=… node scripts/setup.mjs [https://worker-address]
const { BOT_TOKEN, HOOK_SECRET } = process.env;
const origin = process.argv[2] ?? "https://jarvis-bot.credo-x5.workers.dev";
if (!BOT_TOKEN || !HOOK_SECRET) {
  console.error("Set BOT_TOKEN and HOOK_SECRET in the environment.");
  process.exit(1);
}

async function call(method, body = {}) {
  let data;
  try {
    const res = await fetch(`https://api.telegram.org/bot${BOT_TOKEN}/${method}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
    data = await res.json();
  } catch {
    data = { ok: false, description: "network" };
  }
  console.log(`${data.ok ? "ok  " : "FAIL"} ${method}${data.ok ? "" : `: ${data.description}`}`);
  if (!data.ok) process.exitCode = 1;
  return data.result;
}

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
  },
};
const list = (lang) => Object.entries(commands[lang]).map(([command, description]) => ({ command, description }));

await call("setMyCommands", { commands: list("ru") });
await call("setMyCommands", { commands: list("ru"), language_code: "ru" });
await call("setMyCommands", { commands: list("en"), language_code: "en" });
await call("setMySettings", {
  supports_inline_queries: true,
  inline_query_placeholder: "Поделиться Джарвисом",
  can_join_groups: false,
});
await call("setWebhook", {
  url: `${origin}/hook`,
  secret_token: HOOK_SECRET,
  allowed_updates: ["message", "callback_query", "inline_query", "my_chat_member"],
  max_connections: 100,
});
const info = await call("getWebhookInfo");
if (info) console.log({ url: info.url, pending: info.pending_update_count, lastError: info.last_error_message });
