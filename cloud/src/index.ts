// Jarvis Cloud, by subscription. Holds the DeepSeek and Yandex SpeechKit keys
// as Worker secrets, hands each device a signed token, and forwards chat, web
// tools, speech synthesis and speech recognition for devices with a paid plan,
// with daily limits per subscription and for the whole service.

import {
  type Counters,
  chatCost,
  day,
  issueToken,
  type Kind,
  type Limits,
  overLimit,
  type Prices,
  STT_BYTES_PER_SECOND,
  secondsToMidnight,
  sttText,
  sttUnits,
  type TokenUsage,
  ttsUnits,
  usageFromSseLine,
  utf8ByteLength,
  verifyToken,
} from "./core";
import { activate, DEVICES, planOf } from "./subs";

const DEEPSEEK = "https://api.deepseek.com";
const SPEECHKIT_TTS = "https://tts.api.ml.yandexcloud.kz/tts/v3/utteranceSynthesis";
const SPEECHKIT_STT = "https://stt.api.ml.yandexcloud.kz/stt/v3";
const MODELS = ["deepseek-flash"];
const MAX_OUTPUT = 8192;
// DeepSeek Flash's advertised maximum context.
const MAX_PROMPT_TOKENS = 1_048_576;
const MAX_CHAT_BODY = 12 * 1024 * 1024;
const MAX_TOOL_BODY = 64 * 1024;
const MAX_TTS_CHARS = 1200;
/** Access codes one address may try in a day. */
const CODE_TRIES = 20;
/** 30 s of 16 kHz mono LINEAR16. */
const MAX_STT_BYTES = 30 * STT_BYTES_PER_SECOND;

const num = (v: string, fallback: number) => (Number.isFinite(Number(v)) && v !== "" ? Number(v) : fallback);

function limits(env: Env): Limits {
  return {
    chat: num(env.LIMIT_CHAT, 200),
    web: num(env.LIMIT_WEB, 40),
    tts: num(env.LIMIT_TTS, 300),
    sttSeconds: num(env.LIMIT_STT_SECONDS, 1200),
    registrations: num(env.LIMIT_REGISTRATIONS, 5),
    usd: num(env.BUDGET_USD, 3),
    tenge: num(env.BUDGET_TENGE, 1500),
  };
}

function prices(env: Env): Prices {
  return {
    inMiss: num(env.PRICE_IN_MISS, 0.3),
    inHit: num(env.PRICE_IN_HIT, 0.006),
    out: num(env.PRICE_OUT, 1.2),
    tool: num(env.PRICE_TOOL, 0.005),
    tts: num(env.PRICE_TTS, 1),
    stt15: num(env.PRICE_STT_15S, 1.5),
  };
}

function json(body: unknown, status = 200, headers: HeadersInit = {}): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", ...headers },
  });
}

/** OpenAI-style error; `jarvis_limit` tells the app not to retry. */
function fail(status: number, message: string, code = "jarvis_error", headers: HeadersInit = {}): Response {
  return json({ error: { message, code } }, status, headers);
}

/** DeepSeek turned our own account away: no money on it (402) or a dead key
 *  (401). Installed versions show the words of a 424 at once and go to a
 *  backup; a 5xx they tried three times and showed only as «HTTP 503», a
 *  `jarvis_limit` the chat calls a daily limit. The words must not say
 *  «временно»: the app takes it as a reason to try again. */
function accountRefused(upstream: number): Response | null {
  if (upstream !== 401 && upstream !== 402) return null;
  console.error(JSON.stringify({ event: "deepseek_account", status: upstream, topUp: upstream === 402 }));
  return fail(
    424,
    "Jarvis Cloud сейчас недоступен. Чтобы не ждать, подключите свой аккаунт или ключ: Настройки → Модель.",
    "jarvis_down",
  );
}

/** No paid plan. A 424 for the same reasons as above. */
const unpaid = () =>
  fail(
    424,
    "Jarvis Cloud работает по подписке. Её можно оформить в Telegram-боте @desk_voice_bot. Бесплатно: подключите свой аккаунт, ключ или модель на компьютере в разделе Настройки → Модель.",
    "jarvis_paid",
  );

function readCounters(db: D1Database, today: string, subjects: string[]): D1PreparedStatement {
  const marks = subjects.map(() => "?").join(",");
  return db
    .prepare(`SELECT subject, kind, amount FROM usage WHERE day = ? AND subject IN (${marks})`)
    .bind(today, ...subjects);
}

type UsageRow = { subject: string; kind: Kind; amount: number };
type Charge = [subject: string, kind: Kind, amount: number];
type RequestCharges = [[string, "chat" | "tts" | "stt", number], ["global", "usd" | "tenge", number]];

function reserve(db: D1Database, today: string, items: [...Charge, cap: number][]): D1PreparedStatement {
  const values = items.map(() => "(?, ?, ?, ?, ?)").join(", ");
  return db
    .prepare(`
    WITH requested(day, subject, kind, amount, cap) AS (VALUES ${values})
    INSERT INTO usage (day, subject, kind, amount)
    SELECT day, subject, kind, amount FROM requested
    WHERE NOT EXISTS (
      SELECT 1 FROM requested r
      LEFT JOIN usage u ON u.day = r.day AND u.subject = r.subject AND u.kind = r.kind
      WHERE COALESCE(u.amount, 0) >= r.cap OR
        CASE WHEN r.kind = 'stt'
          THEN ROUND((COALESCE(u.amount, 0) + r.amount) * ${STT_BYTES_PER_SECOND}) / ${STT_BYTES_PER_SECOND}
          ELSE COALESCE(u.amount, 0) + r.amount
        END > r.cap
    )
    ON CONFLICT (day, subject, kind) DO UPDATE SET amount = usage.amount + excluded.amount
  `)
    .bind(...items.flatMap((item) => [today, ...item]));
}

async function adjust(db: D1Database, today: string, items: Charge[]): Promise<void> {
  const stmt = db.prepare("UPDATE usage SET amount = amount + ? WHERE day = ? AND subject = ? AND kind = ?");
  await db.batch(items.map(([s, k, n]) => stmt.bind(n, today, s, k)));
}

async function device(req: Request, env: Env): Promise<string | null> {
  const auth = req.headers.get("authorization") ?? "";
  const token = auth.startsWith("Bearer ") ? auth.slice(7).trim() : "";
  return token ? verifyToken(env.TOKEN_SECRET, token) : null;
}

async function register(req: Request, env: Env, now: Date): Promise<Response> {
  const ip = req.headers.get("cf-connecting-ip") ?? "unknown";
  const today = day(now);
  const subject = `ip:${ip}`;
  const r = await reserve(env.DB, today, [[subject, "reg", 1, limits(env).registrations]]).run();
  if (!r.meta.changes) {
    return fail(429, "Слишком много новых устройств с этого адреса сегодня.", "jarvis_limit", {
      "retry-after": String(secondsToMidnight(now)),
    });
  }
  const id = crypto.randomUUID();
  return json({ token: await issueToken(env.TOKEN_SECRET, id) });
}

/** An access code typed in the app. */
async function connect(req: Request, env: Env, id: string, now: Date): Promise<Response> {
  const body = await toolBody(req);
  let code: unknown;
  try {
    code = (JSON.parse(body ?? "") as { code?: unknown }).code;
  } catch {
    // answered below
  }
  if (typeof code !== "string") return fail(400, "Нет кода доступа.");
  const ip = `ip:${req.headers.get("cf-connecting-ip") ?? "unknown"}`;
  if (!(await reserve(env.DB, day(now), [[ip, "code", 1, CODE_TRIES]]).run()).meta.changes)
    return fail(429, "Слишком много попыток. Попробуйте завтра.", "jarvis_limit");
  const plan = await activate(env.DB, id, code, now.getTime());
  if (plan === "unknown") return fail(404, "Такого кода нет. Проверьте, что он скопирован целиком.", "jarvis_code");
  if (plan === "ended") return fail(410, "Подписка с этим кодом закончилась. Продлите её в боте.", "jarvis_code");
  return status(id, env, now);
}

async function status(id: string, env: Env, now: Date): Promise<Response> {
  const c: Counters = {};
  const plan = await planOf(env.DB, id, now.getTime());
  const subject = plan ? `sub:${plan.id}` : id;
  for (const r of (await readCounters(env.DB, day(now), [subject]).all<UsageRow>()).results) c[r.kind] = r.amount;
  const l = limits(env);
  return json({
    day: day(now),
    resetsIn: secondsToMidnight(now),
    plan: plan && { until: plan.until, devices: DEVICES },
    chat: { used: c.chat ?? 0, limit: l.chat },
    tts: { used: c.tts ?? 0, limit: l.tts },
    sttSeconds: { used: Math.round(c.stt ?? 0), limit: l.sttSeconds },
  });
}

async function reserveRequest(env: Env, now: Date, charges: RequestCharges): Promise<Response | null> {
  const [[id, kind, units], [global, currency, cost]] = charges;
  const l = limits(env);
  const today = day(now);
  const [snapshot, reservation] = await env.DB.batch<UsageRow>([
    readCounters(env.DB, today, [id, global]),
    reserve(env.DB, today, [
      [id, kind, units, { chat: l.chat, tts: l.tts, stt: l.sttSeconds }[kind]],
      [global, currency, cost, currency === "usd" ? l.usd : l.tenge],
    ]),
  ]);
  if (!snapshot || !reservation) throw new Error("Missing quota reservation result.");
  if (reservation.meta.changes === 2) return null;
  const own: Counters = {};
  const shared: Counters = {};
  for (const r of snapshot.results) (r.subject === id ? own : shared)[r.kind] = r.amount;
  const why = overLimit(kind, own, shared, l, units, cost);
  if (!why) throw new Error("Quota reservation failed without a limit being reached.");
  return fail(429, why, "jarvis_limit", { "retry-after": String(secondsToMidnight(now)) });
}

function refund(db: D1Database, today: string, charges: Charge[]): Promise<void> {
  return adjust(
    db,
    today,
    charges.map(([s, k, n]) => [s, k, -n]),
  );
}

async function chat(req: Request, env: Env, ctx: ExecutionContext, id: string, now: Date): Promise<Response> {
  const size = Number(req.headers.get("content-length") ?? 0);
  if (size > MAX_CHAT_BODY) return fail(413, "Запрос к модели слишком большой.");
  let body: Record<string, unknown>;
  try {
    const parsed = await req.json();
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return fail(400, "Некорректный JSON.");
    }
    body = { ...parsed };
  } catch {
    return fail(400, "Некорректный JSON.");
  }
  if (!MODELS.includes(String(body.model))) body.model = MODELS[0];
  const asked = Number(body.max_tokens ?? body.max_completion_tokens ?? MAX_OUTPUT);
  const maxTokens = Number.isFinite(asked) && asked >= 1 ? Math.min(Math.floor(asked), MAX_OUTPUT) : MAX_OUTPUT;
  body.max_tokens = maxTokens;
  delete body.max_completion_tokens;
  delete body.n;
  const stream = body.stream === true;
  if (stream) body.stream_options = { include_usage: true };

  const payload = JSON.stringify(body);
  const framing = 128 + 16 * (Array.isArray(body.messages) ? body.messages.length : 0);
  // UTF-8 bytes give a conservative estimate without a model tokenizer.
  const promptTokens = Math.min(MAX_PROMPT_TOKENS, utf8ByteLength(payload) + framing);
  const p = prices(env);
  const reserved = chatCost(
    { prompt_tokens: promptTokens, completion_tokens: maxTokens },
    {
      ...p,
      inMiss: Math.max(p.inHit, p.inMiss, 0),
      out: Math.max(p.out, 0),
    },
  );
  const today = day(now);
  const charges: RequestCharges = [
    [id, "chat", 1],
    ["global", "usd", reserved],
  ];
  const blocked = await reserveRequest(env, now, charges);
  if (blocked) return blocked;
  const upstream = await fetch(`${DEEPSEEK}/v1/chat/completions`, {
    method: "POST",
    headers: { authorization: `Bearer ${env.DEEPSEEK_KEY}`, "content-type": "application/json" },
    body: payload,
  });
  if (!upstream.ok) {
    await refund(env.DB, today, charges);
    console.log(JSON.stringify({ event: "deepseek_refused", status: upstream.status }));
    return accountRefused(upstream.status) ?? fail(upstream.status, `Модель ответила ошибкой ${upstream.status}.`);
  }
  const settle = async (u: TokenUsage | null) => {
    // Without trustworthy usage, keep the estimated reservation; output may include unseen reasoning.
    if (
      !u ||
      ![u.prompt_tokens, u.completion_tokens].every((n) => typeof n === "number" && Number.isSafeInteger(n) && n >= 0)
    )
      return;
    const cached = u.prompt_cache_hit_tokens ?? u.prompt_tokens_details?.cached_tokens;
    const actual = chatCost(
      {
        prompt_tokens: u.prompt_tokens,
        completion_tokens: u.completion_tokens,
        prompt_cache_hit_tokens: typeof cached === "number" && Number.isSafeInteger(cached) && cached >= 0 ? cached : 0,
      },
      p,
    );
    if (Number.isFinite(actual) && actual >= 0) {
      await adjust(env.DB, today, [["global", "usd", actual - reserved]]);
    }
  };
  if (!stream || !upstream.body) {
    const text = await upstream.text();
    let u: TokenUsage | null = null;
    try {
      u = (JSON.parse(text) as { usage?: TokenUsage }).usage ?? null;
    } catch {
      // passed through as is
    }
    ctx.waitUntil(settle(u));
    return new Response(text, { headers: { "content-type": "application/json" } });
  }
  const [client, meter] = upstream.body.tee();
  ctx.waitUntil(
    (async () => {
      const reader = meter.pipeThrough(new TextDecoderStream()).getReader();
      let pending = "";
      let usage: TokenUsage | null = null;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        const lines = (pending + value).split("\n");
        pending = lines.pop() ?? "";
        for (const line of lines) {
          const u = usageFromSseLine(line);
          if (u) usage = u;
        }
      }
      if (pending) {
        const u = usageFromSseLine(pending);
        if (u) usage = u;
      }
      await settle(usage);
    })(),
  );
  return new Response(client, {
    headers: { "content-type": "text/event-stream; charset=utf-8", "cache-control": "no-cache" },
  });
}

async function toolBody(req: Request): Promise<string | null> {
  if (Number(req.headers.get("content-length")) > MAX_TOOL_BODY) return null;
  if (!req.body) return "";
  const reader = req.body.getReader();
  const bytes = new Uint8Array(MAX_TOOL_BODY);
  let size = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return new TextDecoder().decode(bytes.subarray(0, size));
      if (size + value.byteLength > MAX_TOOL_BODY) {
        void reader.cancel().catch(() => {});
        return null;
      }
      bytes.set(value, size);
      size += value.byteLength;
    }
  } finally {
    reader.releaseLock();
  }
}

async function tool(req: Request, env: Env, id: string, name: string, now: Date): Promise<Response> {
  if (name !== "search" && name !== "fetch") return fail(404, "Нет такого инструмента.");
  const body = await toolBody(req);
  if (body === null) return fail(413, "Запрос слишком большой.");
  const charges: RequestCharges = [
    [id, "chat", 1],
    ["global", "usd", Math.max(0, prices(env).tool)],
  ];
  const search: Charge = [id, "web", 1];
  if (!(await reserve(env.DB, day(now), [[...search, limits(env).web]]).run()).meta.changes)
    return fail(
      429,
      "Поиски в интернете по подписке на сегодня закончились. Они обновятся в 00:00 UTC.",
      "jarvis_limit",
      {
        "retry-after": String(secondsToMidnight(now)),
      },
    );
  const blocked = await reserveRequest(env, now, charges);
  if (blocked) {
    await refund(env.DB, day(now), [search]);
    return blocked;
  }
  const upstream = await fetch(`${DEEPSEEK}/v1/tools/${name}`, {
    method: "POST",
    headers: { authorization: `Bearer ${env.DEEPSEEK_KEY}`, "content-type": "application/json" },
    body,
  });
  const refused = accountRefused(upstream.status);
  if (refused) {
    await refund(env.DB, day(now), [...charges, search]);
    return refused;
  }
  return new Response(upstream.body, {
    status: upstream.status,
    headers: { "content-type": upstream.headers.get("content-type") ?? "application/json" },
  });
}

interface TtsBody {
  text?: unknown;
  [k: string]: unknown;
}

async function tts(req: Request, env: Env, id: string, now: Date): Promise<Response> {
  let body: TtsBody;
  try {
    body = await req.json();
  } catch {
    return fail(400, "Некорректный JSON.");
  }
  const text = typeof body.text === "string" ? body.text : "";
  if (!text.trim()) return fail(400, "Пустой текст.");
  if ([...text].length > MAX_TTS_CHARS) return fail(413, "Слишком длинная фраза для озвучки.");
  const charges: RequestCharges = [
    [id, "tts", 1],
    ["global", "tenge", ttsUnits(text) * Math.max(0, prices(env).tts)],
  ];
  const blocked = await reserveRequest(env, now, charges);
  if (blocked) return blocked;
  const upstream = await fetch(SPEECHKIT_TTS, {
    method: "POST",
    headers: { authorization: `Api-Key ${env.YANDEX_KEY}`, "content-type": "application/json" },
    body: JSON.stringify({ ...body, unsafeMode: [...text].length > 240 }),
  });
  if (!upstream.ok) {
    await refund(env.DB, day(now), charges);
    console.log(JSON.stringify({ event: "speechkit_tts_refused", status: upstream.status }));
    return fail(upstream.status === 429 ? 429 : 503, "Голос Яндекса сейчас недоступен.");
  }
  return new Response(upstream.body, { headers: { "content-type": "application/json" } });
}

function b64(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

/** Raw 16 kHz mono LINEAR16 in, `{ text }` out. SpeechKit in Kazakhstan has
 *  no synchronous REST recognition, so this is the async API polled briskly. */
async function stt(req: Request, env: Env, id: string, now: Date): Promise<Response> {
  const started = Date.now();
  const audio = new Uint8Array(await req.arrayBuffer());
  if (audio.length < 3200) return fail(400, "Слишком короткая запись.");
  if (audio.length > MAX_STT_BYTES) return fail(413, "Запись длиннее 30 секунд.");
  const seconds = audio.length / STT_BYTES_PER_SECOND;
  const charges: RequestCharges = [
    [id, "stt", seconds],
    ["global", "tenge", sttUnits(seconds) * Math.max(0, prices(env).stt15)],
  ];
  const blocked = await reserveRequest(env, now, charges);
  if (blocked) return blocked;
  const headers = { authorization: `Api-Key ${env.YANDEX_KEY}`, "content-type": "application/json" };
  const op = await fetch(`${SPEECHKIT_STT}/recognizeFileAsync`, {
    method: "POST",
    headers,
    body: JSON.stringify({
      content: b64(audio),
      recognitionModel: {
        model: "general",
        audioFormat: { rawAudio: { audioEncoding: "LINEAR16_PCM", sampleRateHertz: "16000", audioChannelCount: "1" } },
        textNormalization: { textNormalization: "TEXT_NORMALIZATION_ENABLED", literatureText: true },
        languageRestriction: { restrictionType: "WHITELIST", languageCode: ["ru-RU", "en-US"] },
      },
    }),
  });
  if (!op.ok) {
    await refund(env.DB, day(now), charges);
    console.log(JSON.stringify({ event: "speechkit_stt_refused", status: op.status }));
    return fail(op.status === 429 ? 429 : 503, "Распознавание Яндекса сейчас недоступно.");
  }
  const { id: opId } = (await op.json()) as { id?: string };
  if (!opId) return fail(503, "Распознавание Яндекса не приняло запись.");
  for (let wait = 150; Date.now() - started < 12_000; wait = Math.min(wait + 50, 400)) {
    await new Promise((r) => setTimeout(r, wait));
    const res = await fetch(`${SPEECHKIT_STT}/getRecognition?operationId=${encodeURIComponent(opId)}`, { headers });
    if (res.ok) return json({ text: sttText(await res.text()), ms: Date.now() - started });
    // 404 with "not ready" until the operation is done.
    await res.body?.cancel();
    if (res.status !== 404 && res.status !== 400) return fail(503, "Распознавание Яндекса ответило ошибкой.");
  }
  return fail(504, "Распознавание Яндекса не успело ответить.");
}

export default {
  async fetch(req, env, ctx): Promise<Response> {
    const url = new URL(req.url);
    const now = new Date();
    const path = url.pathname.replace(/\/+$/, "");
    try {
      if (req.method === "GET" && (path === "" || path === "/health"))
        return json({ ok: true, service: "jarvis-cloud" });
      if (req.method === "POST" && path === "/v1/register") return register(req, env, now);
      const id = await device(req, env);
      if (!id) return fail(401, "Нет токена устройства Jarvis Cloud.", "jarvis_token");
      if (req.method === "GET" && path === "/v1/status") return status(id, env, now);
      if (req.method === "GET" && path === "/v1/models")
        return json({ object: "list", data: MODELS.map((m) => ({ id: m, object: "model" })) });
      if (req.method !== "POST") return fail(405, "Метод не поддерживается.");
      if (path === "/v1/subscription") return connect(req, env, id, now);
      const costs = path === "/v1/chat/completions" || path === "/v1/tts" || path === "/v1/stt";
      if (!costs && !path.startsWith("/v1/tools/")) return fail(404, "Нет такого адреса.");
      const plan = await planOf(env.DB, id, now.getTime());
      if (!plan) return unpaid();
      // The limits belong to the subscription, not to each of its computers.
      const who = `sub:${plan.id}`;
      // The budget of the service grows with what has been paid for.
      const budget = Math.max(num(env.BUDGET_USD, 3), plan.active * num(env.BUDGET_USD_PER_PLAN, 0.4));
      const paid: Env = { ...env, BUDGET_USD: String(budget) as Env["BUDGET_USD"] };
      if (path === "/v1/chat/completions") return chat(req, paid, ctx, who, now);
      if (path === "/v1/tts") return tts(req, paid, who, now);
      if (path === "/v1/stt") return stt(req, paid, who, now);
      return tool(req, paid, who, path.slice("/v1/tools/".length), now);
    } catch (e) {
      console.log(JSON.stringify({ event: "error", path, message: e instanceof Error ? e.message : String(e) }));
      return fail(500, "Внутренняя ошибка Jarvis Cloud.");
    }
  },
} satisfies ExportedHandler<Env>;
