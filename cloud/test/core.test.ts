import { afterEach, describe, expect, it, vi } from "vitest";
import {
  chatCost, issueToken, overLimit, secondsToMidnight, sttText, ttsUnits, usageFromSse, usageFromSseLine, utf8ByteLength, verifyToken,
} from "../src/core";

const limits = { chat: 300, tts: 300, sttSeconds: 1200, registrations: 5, usd: 3, tenge: 1500 };
const prices = { inMiss: 0.3, inHit: 0.006, out: 1.2, tool: 0.005, tts: 1, stt15: 1.5 };

describe("device tokens", () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it("verifies its own signature and nothing else", async () => {
    const id = "123e4567-e89b-42d3-a456-426614174000";
    const t = await issueToken("secret", id);
    expect(await verifyToken("secret", t)).toBe(id);
    expect(await verifyToken("other", t)).toBeNull();
    expect(await verifyToken("secret", t.replace(id, "123e4567-e89b-42d3-a456-426614174001"))).toBeNull();
    expect(await verifyToken("secret", "sk-something")).toBeNull();
  });

  it("caches imported HMAC keys per secret and handles rotation and eviction", async () => {
    const id = "123e4567-e89b-42d3-a456-426614174000";
    const importSpy = vi.spyOn(crypto.subtle, "importKey");

    const s1 = "cache-secret-1";
    const s2 = "cache-secret-2";
    const t1 = await issueToken(s1, id);
    expect(await verifyToken(s1, t1)).toBe(id);
    expect(await verifyToken(s1, t1)).toBe(id);
    expect(importSpy).toHaveBeenCalledTimes(1);

    // Rotating to a new secret imports a separate key without returning stale keys.
    const t2 = await issueToken(s2, id);
    expect(await verifyToken(s2, t2)).toBe(id);
    expect(await verifyToken(s2, t1)).toBeNull();
    expect(await verifyToken(s1, t2)).toBeNull();
    expect(importSpy).toHaveBeenCalledTimes(2);

    // Rotating through more than the cache bound evicts old entries and re-imports cleanly.
    for (let i = 0; i < 10; i++) {
      const s = `rotate-secret-${i}`;
      const tok = await issueToken(s, id);
      expect(await verifyToken(s, tok)).toBe(id);
    }
    const callsAfterRotation = importSpy.mock.calls.length;
    expect(callsAfterRotation).toBe(12);
    expect(await verifyToken(s1, t1)).toBe(id);
    expect(importSpy).toHaveBeenCalledTimes(callsAfterRotation + 1);
  });

  it("evicts rejected importKey promises so subsequent calls can retry", async () => {
    const id = "123e4567-e89b-42d3-a456-426614174000";
    const importSpy = vi.spyOn(crypto.subtle, "importKey");
    importSpy.mockRejectedValueOnce(new Error("transient import failure"));

    const secret = "retry-secret";
    await expect(issueToken(secret, id)).rejects.toThrow("transient import failure");
    const token = await issueToken(secret, id);
    expect(await verifyToken(secret, token)).toBe(id);
    expect(importSpy).toHaveBeenCalledTimes(2);
  });
});

describe("limits", () => {
  it("stops a device at its own limit and everyone at the budget", () => {
    expect(overLimit("chat", { chat: 299 }, {}, limits)).toBeNull();
    expect(overLimit("chat", { chat: 300 }, {}, limits)).toMatch(/устройства/);
    expect(overLimit("chat", {}, { usd: 3 }, limits)).toMatch(/бюджет/);
    expect(overLimit("tts", {}, { usd: 3 }, limits)).toBeNull();
    expect(overLimit("stt", { stt: 1200 }, {}, limits)).toMatch(/распознавания/);
    expect(overLimit("stt", {}, { tenge: 1500 }, limits)).toMatch(/бюджет/);
  });

  it("resets at UTC midnight", () => {
    expect(secondsToMidnight(new Date("2026-11-23T23:59:00Z"))).toBe(60);
  });
});

describe("costs", () => {
  it("prices cache hits apart from misses", () => {
    const c = chatCost({ prompt_tokens: 1_000_000, prompt_cache_hit_tokens: 500_000, completion_tokens: 1_000_000 }, prices);
    expect(c).toBeCloseTo(0.15 + 0.003 + 1.2);
    expect(ttsUnits("а".repeat(251))).toBe(2);
  });

  it("finds the usage chunk at the end of a stream", () => {
    const sse = 'data: {"choices":[{"delta":{"content":"hi"}}]}\n\ndata: {"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":2}}\n\ndata: [DONE]\n';
    expect(usageFromSse(sse)).toEqual({ prompt_tokens: 10, completion_tokens: 2 });
    expect(usageFromSse("data: [DONE]\n")).toBeNull();
  });

  it("handles CRLF endings, trailing lines without newline, and null usage chunks", () => {
    const crlf = 'data: {"choices":[],"usage":null}\r\n\r\ndata: {"choices":[],"usage":{"prompt_tokens":12,"completion_tokens":5}}\r\n\r\ndata: [DONE]\r\n';
    expect(usageFromSse(crlf)).toEqual({ prompt_tokens: 12, completion_tokens: 5 });

    const noTrailingNewline = 'data: {"choices":[],"usage":{"prompt_tokens":7,"completion_tokens":3}}';
    expect(usageFromSse(noTrailingNewline)).toEqual({ prompt_tokens: 7, completion_tokens: 3 });

    expect(usageFromSseLine('data: {"usage":{"prompt_tokens":1,"completion_tokens":2}}\r')).toEqual({ prompt_tokens: 1, completion_tokens: 2 });
    expect(usageFromSseLine('data: {"usage":null}\r')).toBeNull();
    expect(usageFromSseLine('data: {"usage":{broken')).toBeNull();
    expect(usageFromSseLine('event: message\r')).toBeNull();
  });

  it("counts UTF-8 bytes identically to TextEncoder across ASCII, multibyte, and surrogates", () => {
    const encoder = new TextEncoder();
    const cases = [
      "",
      "hello, world! 12345",
      "Привет, мир!", // 2-byte Cyrillic
      "café naïve résumé", // 2-byte Latin-1
      "日本語テスト € ☃", // 3-byte BMP
      "🚀🔥👨‍👩‍👧‍👦𝄞", // 4-byte surrogate pairs
      "\uD800", // lone high surrogate at EOF -> U+FFFD (3 bytes)
      "\uDBFFa", // lone high surrogate before ASCII -> 3 + 1
      "\uDC00", // lone low surrogate -> U+FFFD (3 bytes)
      "\uDC00\uD800", // reversed surrogate pair -> 3 + 3
      "\uD800\uD800\uDC00", // lone high followed by valid pair -> 3 + 4
      "mix: a + я + 中 + 😀 + \uD83D + \uDE00",
    ];
    for (const sample of cases) {
      expect(utf8ByteLength(sample)).toBe(encoder.encode(sample).byteLength);
    }
  });
});

describe("SpeechKit answers", () => {
  it("prefers the normalised refinement and joins utterances", () => {
    const body = [
      { result: { final: { alternatives: [{ text: "открой браузер" }] } } },
      { result: { finalRefinement: { normalizedText: { alternatives: [{ text: "Открой браузер." }] } } } },
      { result: { final: { alternatives: [{ text: "громкость десять" }] } } },
      { result: { finalRefinement: { normalizedText: { alternatives: [{ text: "Громкость 10." }] } } } },
    ].map((m) => JSON.stringify(m)).join("\n");
    expect(sttText(body)).toBe("Открой браузер. Громкость 10.");
    expect(sttText(JSON.stringify({ result: { final: { alternatives: [{ text: "да" }] } } }))).toBe("да");
    expect(sttText("")).toBe("");
  });
});
