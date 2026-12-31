// Official Telegram bot of Jarvis, @desk_voice_bot. A webhook on a Cloudflare
// Worker: no process to keep alive, answers from the data centre next to
// Telegram's. Secrets: BOT_TOKEN, HOOK_SECRET, OWNER_CODE.
import type { Ai } from "./ask";
import { Bot } from "./bot";
import { Store } from "./store";
import { Telegram, type Update } from "./telegram";

const num = (v: string, fallback: number) => (Number(v) > 0 ? Number(v) : fallback);

function bot(env: Env, tg = new Telegram(env.BOT_TOKEN)): Bot {
  return new Bot(tg, new Store(env.DB), env.AI as unknown as Ai, {
    origin: env.ORIGIN,
    ownerCode: env.OWNER_CODE,
    username: env.BOT_USERNAME,
    file: async (path) => {
      const res = await env.ASSETS.fetch(`https://assets${path}`);
      if (!res.ok) throw new Error(`${path}: ${res.status}`);
      return res.blob();
    },
    askPerPerson: num(env.ASK_PER_PERSON, 20),
    askPerDay: num(env.ASK_PER_DAY, 300),
  });
}

/** Compares without telling, by timing, how much of the secret was right. */
export async function same(a: string, b: string): Promise<boolean> {
  const [x, y] = await Promise.all([a, b].map((s) => crypto.subtle.digest("SHA-256", new TextEncoder().encode(s))));
  const [p, q] = [new Uint8Array(x as ArrayBuffer), new Uint8Array(y as ArrayBuffer)];
  return p.reduce((diff, byte, i) => diff | (byte ^ (q[i] ?? 0)), 0) === 0;
}

export default {
  async fetch(request, env, ctx): Promise<Response> {
    const { pathname } = new URL(request.url);
    if (pathname !== "/hook")
      return pathname === "/"
        ? Response.redirect(`https://t.me/${env.BOT_USERNAME}`, 302)
        : new Response("Not found", { status: 404 });
    if (
      request.method !== "POST" ||
      !(await same(request.headers.get("x-telegram-bot-api-secret-token") ?? "", env.HOOK_SECRET))
    ) {
      return new Response("Forbidden", { status: 403 });
    }
    const update = await request.json<Update>();
    const started = Date.now();
    const tg = new Telegram(env.BOT_TOKEN);
    const what = update.callback_query ? `button ${update.callback_query.data}` : (Object.keys(update)[1] ?? "update");
    ctx.waitUntil(
      bot(env, tg)
        .handle(update)
        .then(() => console.log(`${what} [${request.cf?.colo}]: ${Date.now() - started} ms (${tg.log.join(", ")})`))
        .catch((e) => console.error(`${what}:`, e instanceof Error ? e.message : e)),
    );
    // The button stops spinning at once: Telegram runs the method in this response.
    if (update.callback_query)
      return Response.json({ method: "answerCallbackQuery", callback_query_id: update.callback_query.id });
    return new Response(null, { status: 200 });
  },

  async scheduled(event, env): Promise<void> {
    await bot(env).tick(new Date(event.scheduledTime).getUTCMinutes());
  },
} satisfies ExportedHandler<Env>;
