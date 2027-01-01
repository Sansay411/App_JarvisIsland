import { DatabaseSync } from "node:sqlite";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { issueToken } from "../src/core";
import worker from "../src/index";
import { localDb, schema } from "./db";

const secret = "test-secret";
const first = "123e4567-e89b-42d3-a456-426614174000";
const second = "123e4567-e89b-42d3-a456-426614174001";
describe("cloud quota", () => {
  let sqlite: DatabaseSync;
  let db: ReturnType<typeof localDb>;
  let background: Promise<unknown>[];

  beforeEach(() => {
    sqlite = new DatabaseSync(":memory:");
    sqlite.exec(schema);
    db = localDb(sqlite);
    background = [];
    // Two people who have paid, a computer each.
    for (const device of [first, second]) {
      sqlite.prepare("INSERT INTO subs VALUES (?, ?, ?, 0)").run(device, `gift:${device}`, Date.now() + 86_400_000);
      sqlite.prepare("INSERT INTO sub_devices VALUES (?, ?, 0)").run(device, device);
    }
  });

  afterEach(() => {
    sqlite.close();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  async function call(path: string, id: string, body: BodyInit, caps: Record<string, string> = {}) {
    const init: RequestInit & { duplex: "half" } = {
      method: "POST",
      headers: { authorization: `Bearer ${await issueToken(secret, id)}`, "cf-connecting-ip": "192.0.2.1" },
      body,
      duplex: "half",
    };
    const req = new Request(`https://jarvis.example/v1/${path}`, init);
    return worker.fetch(req, { DB: db, TOKEN_SECRET: secret, ...caps } as unknown as Parameters<typeof worker.fetch>[1], {
      waitUntil: (p: Promise<unknown>) => background.push(p),
    } as Parameters<typeof worker.fetch>[2]);
  }

  function used(subject: string, kind: string) {
    const who = subject === first || subject === second ? `sub:${subject}` : subject;
    return sqlite.prepare("SELECT amount FROM usage WHERE subject = ? AND kind = ?").get(who, kind)?.amount ?? 0;
  }

  async function expectLimit(response: Response, message: RegExp) {
    expect(response.status).toBe(429);
    expect(Number(response.headers.get("retry-after"))).toBeGreaterThan(0);
    expect(await response.json()).toMatchObject({ error: { code: "jarvis_limit", message: expect.stringMatching(message) } });
  }

  it("admits only one parallel request at the device cap without charging the rejected request", async () => {
    const upstream = vi.fn(async () => new Response("{}"));
    vi.stubGlobal("fetch", upstream);
    const responses = await Promise.all(Array.from({ length: 8 }, () =>
      call("tts", first, JSON.stringify({ text: "hello" }), { LIMIT_TTS: "1" }),
    ));
    expect(responses.filter((r) => r.ok)).toHaveLength(1);
    await Promise.all(responses.filter((r) => !r.ok).map((r) => expectLimit(r, /подписки/)));
    expect(upstream).toHaveBeenCalledTimes(1);
    expect(used(first, "tts")).toBe(1);
    expect(used("global", "tenge")).toBe(1);
  });

  it("enforces the prospective shared speech spend across devices, and refunds a refusal", async () => {
    const upstream = vi.fn(async () => new Response("{}"));
    vi.stubGlobal("fetch", upstream);
    const caps = { BUDGET_TENGE: "3" };
    const text = JSON.stringify({ text: "a".repeat(251) }); // two units
    const [one, two] = await Promise.all([call("tts", first, text, caps), call("tts", second, text, caps)]);
    expect(upstream).toHaveBeenCalledTimes(1);
    expect([one.status, two.status].sort()).toEqual([200, 429]);
    await expectLimit(one.ok ? two : one, /бюджет/);
    const blockedDevice = one.ok ? second : first;
    expect(used(blockedDevice, "tts")).toBe(0);
    expect(used("global", "tenge")).toBe(2);

    upstream.mockResolvedValueOnce(new Response(null, { status: 503 }));
    const small = JSON.stringify({ text: "hello" });
    expect((await call("tts", blockedDevice, small, caps)).status).toBe(503);
    expect(used(blockedDevice, "tts")).toBe(0);
    expect(used("global", "tenge")).toBe(2);
    expect((await call("tts", blockedDevice, small, caps)).status).toBe(200);
    expect(used("global", "tenge")).toBe(3);
  });

  it.each([401, 402])("says in words that our DeepSeek account was refused (%i), and charges nobody", async (status) => {
    vi.spyOn(console, "log").mockImplementation(() => {});
    const loud = vi.spyOn(console, "error").mockImplementation(() => {});
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({ error: { message: "Insufficient Balance" } }, { status })));
    const chat = JSON.stringify({ model: "deepseek-flash", messages: [{ role: "user", content: "привет" }], max_tokens: 5 });
    for (const [path, body] of [["chat/completions", chat], ["tools/search", "{}"]] as const) {
      const res = await call(path, first, body);
      expect(res.status).toBe(424);
      const { error } = (await res.json()) as { error: { code: string; message: string } };
      expect(error.code).toBe("jarvis_down");
      expect(error.message).toMatch(/недоступен.*Настройки/);
      expect(error.message).not.toMatch(/Balance|временно/);
    }
    expect(loud).toHaveBeenCalledTimes(2);
    expect(used(first, "chat")).toBe(0);
    expect(used("global", "usd")).toBe(0);
  });

  it("allows STT recordings that exactly fill the remaining fractional seconds", async () => {
    const upstream = vi.fn(async (url: string) => url.includes("recognizeFileAsync")
      ? Response.json({ id: "test-operation" })
      : new Response("{}"));
    vi.stubGlobal("fetch", upstream);
    const caps = { LIMIT_STT_SECONDS: "0.3" };
    expect((await call("stt", first, new Uint8Array(3200), caps)).status).toBe(200);
    expect((await call("stt", first, new Uint8Array(6400), caps)).status).toBe(200);
    await expectLimit(await call("stt", first, new Uint8Array(3200), caps), /распознавания/);
    expect(upstream).toHaveBeenCalledTimes(4);
    expect(used(first, "stt")).toBeCloseTo(0.3);
  });

  it("cancels an overlong tool body without charging quota or waiting for EOF", async () => {
    const upstream = vi.fn(async () => new Response("{}"));
    const cancel = vi.fn();
    vi.stubGlobal("fetch", upstream);
    const stream = new ReadableStream({
      start(controller) {
        controller.enqueue(new Uint8Array(64 * 1024));
        controller.enqueue(new Uint8Array(1));
      },
      cancel,
    });
    expect((await call("tools/search", first, stream)).status).toBe(413);
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(upstream).not.toHaveBeenCalled();
    expect(used(first, "chat")).toBe(0);
    expect((await call("tools/search", first, "a".repeat(64 * 1024))).status).toBe(200);
  });

  it("counts in-flight chat spend, then settles a stream at its reported cost", async () => {
    let finish!: () => void;
    const stream = new ReadableStream({
      start(controller) {
        finish = () => {
          controller.enqueue(new TextEncoder().encode('data: {"usage":{"prompt_tokens":10,"completion_tokens":2}}\n\n'));
          controller.close();
        };
      },
    });
    const upstream = vi.fn(async () => Response.json({ usage: { prompt_tokens: 10, completion_tokens: 2 } }));
    upstream.mockResolvedValueOnce(new Response(stream));
    vi.stubGlobal("fetch", upstream);
    const caps = { BUDGET_USD: "0.015", BUDGET_USD_PER_PLAN: "0" };
    const pending = await call("chat/completions", first, JSON.stringify({ stream: true }), caps);
    expect(pending.status).toBe(200);
    await expectLimit(await call("chat/completions", second, "{}", caps), /бюджет/);
    expect(upstream).toHaveBeenCalledTimes(1);
    finish();
    await pending.text();
    await Promise.all(background);
    expect(used("global", "usd")).toBeCloseTo(0.0000054, 12);
    expect((await call("chat/completions", second, "{}", caps)).status).toBe(200);
    await Promise.all(background);
    expect(used(first, "chat")).toBe(1);
    expect(used(second, "chat")).toBe(1);
  });

  it("retains only the size-based reservation when chat usage is missing", async () => {
    const upstream = vi.fn(async () => Response.json({ choices: [] }));
    vi.stubGlobal("fetch", upstream);
    const payload = (content: string) => JSON.stringify({ messages: [{ role: "user", content }], max_tokens: 10 });
    const caps = { BUDGET_USD: "0.001", BUDGET_USD_PER_PLAN: "0" };
    const short = payload("hello");
    expect((await call("chat/completions", first, short, caps)).status).toBe(200);
    await Promise.all(background);
    const smallCharge = Number(used("global", "usd"));
    expect(smallCharge).toBeGreaterThan(0);
    expect(smallCharge).toBeLessThan(0.001);
    expect(used(first, "chat")).toBe(1);

    const long = payload("я".repeat(1000));
    expect((await call("chat/completions", second, long, caps)).status).toBe(200);
    await Promise.all(background);
    const additional = Number(used("global", "usd")) - smallCharge;
    expect(additional - smallCharge).toBeCloseTo((2000 - 5) * 0.3 / 1e6, 12);
    await expectLimit(await call("chat/completions", second, long, caps), /бюджет/);
    expect(upstream).toHaveBeenCalledTimes(2);
    expect(used(second, "chat")).toBe(1);
  });

  it("settles streaming chat usage when SSE lines are split across chunks with CRLF endings", async () => {
    const enc = new TextEncoder();
    const filler = 'data: {"choices":[{"delta":{"content":"' + "x".repeat(400) + '"}}]}\r\n\r\n';
    const splitParts = [
      // Exceed 16 KiB before the usage line to ensure incremental parsing does not rely on a tail window.
      ...Array.from({ length: 50 }, () => filler),
      'data: {"choices":[],"usa',
      'ge":{"prompt_tokens":100,"comp',
      'letion_tokens":25,"prompt_cache_hit_tokens":40}}\r',
      '\n\r\ndata: [DONE]\r\n',
    ];
    const stream = new ReadableStream({
      start(controller) {
        for (const part of splitParts) controller.enqueue(enc.encode(part));
        controller.close();
      },
    });
    vi.stubGlobal("fetch", vi.fn(async () => new Response(stream)));
    const res = await call("chat/completions", first, JSON.stringify({ stream: true }));
    expect(res.status).toBe(200);
    await res.text();
    await Promise.all(background);
    // 60 miss * 0.3 + 40 hit * 0.006 + 25 out * 1.2 = 48.24 per 1M
    expect(used("global", "usd")).toBeCloseTo((60 * 0.3 + 40 * 0.006 + 25 * 1.2) / 1e6, 12);
  });

  it("flushes a trailing SSE usage line without a terminating newline", async () => {
    const enc = new TextEncoder();
    const stream = new ReadableStream({
      start(controller) {
        controller.enqueue(enc.encode('data: {"choices":[{"delta":{"content":"ok"}}]}\n\n'));
        controller.enqueue(enc.encode('data: {"usage":{"prompt_tokens":50,"completion_tokens":10}}'));
        controller.close();
      },
    });
    vi.stubGlobal("fetch", vi.fn(async () => new Response(stream)));
    const res = await call("chat/completions", first, JSON.stringify({ stream: true }));
    expect(res.status).toBe(200);
    await res.text();
    await Promise.all(background);
    expect(used("global", "usd")).toBeCloseTo((50 * 0.3 + 10 * 1.2) / 1e6, 12);
  });

  it("admits only one parallel registration at the IP cap", async () => {
    const caps = { LIMIT_REGISTRATIONS: "1" };
    const responses = await Promise.all([call("register", first, "", caps), call("register", second, "", caps)]);
    expect(responses.map((r) => r.status).sort()).toEqual([200, 429]);
    await expectLimit(responses.find((r) => !r.ok)!, /адреса/);
    expect(used("ip:192.0.2.1", "reg")).toBe(1);
  });
});
