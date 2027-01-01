import { beforeEach, describe, expect, it, vi } from "vitest";
import { issueToken } from "../src/core";
import worker from "../src/index";
import { balance, cleanCode, DEVICES, grant } from "../src/subs";
import { localDb, schema } from "./db";
import { DatabaseSync } from "node:sqlite";

const secret = "test-secret";
const DAY = 86_400_000;
const device = (n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, "0")}`;

describe("subscriptions", () => {
  let sqlite: DatabaseSync;
  let db: D1Database;
  beforeEach(() => {
    sqlite = new DatabaseSync(":memory:");
    sqlite.exec(schema);
    db = localDb(sqlite) as unknown as D1Database;
  });

  async function call(path: string, id: string, body?: unknown) {
    const req = new Request(`https://jarvis.example/v1/${path}`, {
      method: body === undefined ? "GET" : "POST",
      headers: { authorization: `Bearer ${await issueToken(secret, id)}`, "cf-connecting-ip": "192.0.2.1" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    return worker.fetch(
      req,
      { DB: db, TOKEN_SECRET: secret } as unknown as Parameters<typeof worker.fetch>[1],
      { waitUntil: () => {} } as unknown as Parameters<typeof worker.fetch>[2],
    );
  }
  const error = async (r: Response) => ((await r.json()) as { error: { code: string; message: string } }).error;
  const open = (source: string, until = Date.now() + 30 * DAY) => grant(db, secret, source, until, Date.now());

  it("refuses everything that costs money without a plan, and never calls a provider", async () => {
    const upstream = vi.fn();
    vi.stubGlobal("fetch", upstream);
    for (const path of ["chat/completions", "tools/search", "tools/fetch", "tts", "stt"]) {
      const res = await call(path, device(1), {});
      // Old versions show the words of a 424 and do not try again.
      expect(res.status, path).toBe(424);
      const e = await error(res);
      expect(e.code).toBe("jarvis_paid");
      expect(e.message).toMatch(/подписке.*@desk_voice_bot.*ключ/);
      expect(e.message).not.toMatch(/временно/);
    }
    expect(upstream).not.toHaveBeenCalled();
    expect(await (await call("status", device(1))).json()).toMatchObject({ plan: null });
    vi.unstubAllGlobals();
  });

  it("opens with a code typed carelessly, and shares one daily limit between computers", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({ usage: { prompt_tokens: 1, completion_tokens: 1 } })));
    const code = await open("telegram:5");
    expect(code).toMatch(/^JV(-[0-9A-Z]{5}){4}$/);
    const typed = ` ${code.toLowerCase().replaceAll("-", " ").replaceAll("0", "o").replaceAll("1", "l")} `;
    const res = await call("subscription", device(1), { code: typed });
    expect(res.status).toBe(200);
    expect(await res.json()).toMatchObject({ plan: { devices: DEVICES }, chat: { used: 0, limit: 200 } });
    await call("subscription", device(2), { code });
    expect((await call("chat/completions", device(1), {})).status).toBe(200);
    expect((await call("chat/completions", device(2), {})).status).toBe(200);
    expect(await (await call("status", device(1))).json()).toMatchObject({ chat: { used: 2 } });
    vi.unstubAllGlobals();
  });

  it("stops searching at its own limit, other requests go on", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({})));
    await call("subscription", device(1), { code: await open("telegram:5") });
    for (let i = 0; i < 40; i++) expect((await call("tools/search", device(1), {})).status).toBe(200);
    const res = await call("tools/search", device(1), {});
    expect(res.status).toBe(429);
    expect((await error(res)).message).toMatch(/Поиски/);
    expect((await call("chat/completions", device(1), {})).status).toBe(200);
    vi.unstubAllGlobals();
  });

  it("lets the budget of the service grow with the plans", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => Response.json({})));
    await call("subscription", device(1), { code: await open("telegram:0") });
    const spent = (usd: number) =>
      sqlite
        .prepare("INSERT OR REPLACE INTO usage (day, subject, kind, amount) VALUES (?, 'global', 'usd', ?)")
        .run(new Date().toISOString().slice(0, 10), usd);
    spent(3.5);
    expect((await call("tools/search", device(1), {})).status).toBe(429);
    for (let i = 1; i < 10; i++) await open(`telegram:${i}`);
    expect((await call("tools/search", device(1), {})).status).toBe(200);
    spent(4);
    expect((await call("tools/search", device(1), {})).status).toBe(429);
    vi.unstubAllGlobals();
  });

  it("knows how much money the model has left", async () => {
    const answer = (body: unknown, status = 200) =>
      vi.stubGlobal("fetch", vi.fn(async () => Response.json(body, { status })));
    answer({ is_available: true, balance_infos: [{ currency: "USD", total_balance: "4.50" }] });
    expect(await balance("k")).toBe(4.5);
    answer({ is_available: true, balance_infos: [{ currency: "CNY", total_balance: "72.00" }] });
    expect(await balance("k")).toBeCloseTo(10);
    answer({ is_available: false, balance_infos: [{ currency: "USD", total_balance: "0.00" }] });
    expect(await balance("k")).toBe(0);
    answer({}, 401);
    expect(await balance("k")).toBe(0);
    answer({}, 500);
    await expect(balance("k")).rejects.toThrow("500");
    vi.unstubAllGlobals();
  });

  it("keeps the newest computers only", async () => {
    const code = await open("telegram:5");
    vi.useFakeTimers({ toFake: ["Date"] });
    for (let n = 1; n <= DEVICES + 1; n++) {
      vi.setSystemTime(Date.now() + 1000);
      expect((await call("subscription", device(n), { code })).status).toBe(200);
    }
    vi.useRealTimers();
    expect((await call("chat/completions", device(1), {})).status).toBe(424);
    const { n } = sqlite.prepare("SELECT COUNT(*) n FROM sub_devices").get() as { n: number };
    expect(n).toBe(DEVICES);
  });

  it("ends with the paid time and comes back when it is paid again, with the same code", async () => {
    const code = await open("telegram:5");
    await call("subscription", device(1), { code });
    expect(await open("telegram:5", Date.now() - 1)).toBe(code);
    expect((await call("chat/completions", device(1), {})).status).toBe(424);
    expect((await call("subscription", device(1), { code })).status).toBe(410);
    await open("telegram:5");
    expect(await (await call("status", device(1))).json()).toMatchObject({ plan: { devices: DEVICES } });
  });

  it("knows a wrong code from a right one and stops guessing", async () => {
    const mine = await open("telegram:5");
    expect(await open("telegram:6")).not.toBe(mine);
    for (const code of ["", "JV-123", "JV-00000-00000-00000-00000"])
      expect((await call("subscription", device(1), { code })).status).toBe(404);
    expect((await call("subscription", device(1), {})).status).toBe(400);
    for (let i = 0; i < 17; i++) await call("subscription", device(1), { code: "x" });
    expect((await call("subscription", device(1), { code: mine })).status).toBe(429);
    expect(cleanCode("JV-UUUUU-00000-00000-00000")).toBeNull();
    await expect(grant(db, secret, "someone", 1, 1)).rejects.toThrow();
  });
});
