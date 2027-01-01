import { describe, expect, it } from "vitest";
import {
  type CloudStatus,
  counterSeverity,
  formatCountUsage,
  formatLocalResetTime,
  formatResetCountdown,
  needsUpgradeHint,
  overallSeverity,
  planLine,
  remainingResetSeconds,
  sanitizeCloudStatusError,
  usagePercent,
  usageRatio,
} from "./cloudQuota";

describe("cloudQuota helpers", () => {
  const baseStatus: CloudStatus = {
    day: "2026-12-24",
    resetsIn: 5 * 3600 + 18 * 60,
    plan: { until: Date.UTC(2027, 1, 2, 12), devices: 3 },
    chat: { used: 42, limit: 300 },
  };

  it("says until when the subscription is paid", () => {
    expect(planLine(baseStatus.plan!, "UTC")).toBe("Оплачено до 2 февраля, до 3 компьютеров");
  });

  it("computes usage ratio, percent, and severity thresholds at 80% and 100%", () => {
    expect(usageRatio({ used: 239, limit: 300 })).toBeCloseTo(0.7967, 3);
    expect(counterSeverity({ used: 239, limit: 300 })).toBe("ok");
    expect(counterSeverity({ used: 240, limit: 300 })).toBe("warn");
    expect(counterSeverity({ used: 300, limit: 300 })).toBe("bad");
    expect(counterSeverity({ used: 340, limit: 300 })).toBe("bad");
    expect(usagePercent({ used: 340, limit: 300 })).toBe(100);
    expect(usagePercent({ used: 0, limit: 0 })).toBe(0);
    expect(counterSeverity({ used: 1, limit: 0 })).toBe("bad");
  });

  it("warns when the chat quota runs low", () => {
    expect(overallSeverity(baseStatus)).toBe("ok");
    expect(needsUpgradeHint(baseStatus)).toBe(false);

    const warnStatus: CloudStatus = {
      ...baseStatus,
      chat: { used: 240, limit: 300 },
    };
    expect(overallSeverity(warnStatus)).toBe("warn");
    expect(needsUpgradeHint(warnStatus)).toBe(true);

    const badStatus: CloudStatus = {
      ...warnStatus,
      chat: { used: 300, limit: 300 },
    };
    expect(overallSeverity(badStatus)).toBe("bad");
    expect(needsUpgradeHint(badStatus)).toBe(true);
  });

  it("formats reset countdown and local reset time from resetsIn", () => {
    expect(formatResetCountdown(0)).toBe("менее минуты");
    expect(formatResetCountdown(45)).toBe("менее минуты");
    expect(formatResetCountdown(60)).toBe("1 мин");
    expect(formatResetCountdown(3600)).toBe("1 ч");
    expect(formatResetCountdown(5 * 3600 + 18 * 60)).toBe("5 ч 18 мин");

    // 2026-12-24T18:42:00Z + 5h 18m = 2026-12-25T00:00:00Z -> 05:00 in Asia/Almaty (UTC+5)
    const fetchedAt = Date.parse("2026-12-24T18:42:00Z");
    expect(formatLocalResetTime(5 * 3600 + 18 * 60, fetchedAt, "Asia/Almaty")).toBe("05:00");
    expect(formatLocalResetTime(5 * 3600 + 18 * 60, fetchedAt, "UTC")).toBe("00:00");

    expect(remainingResetSeconds(3600, fetchedAt, fetchedAt + 120_000)).toBe(3480);
    expect(remainingResetSeconds(60, fetchedAt, fetchedAt + 120_000)).toBe(0);
  });

  it("formats request counters", () => {
    expect(formatCountUsage({ used: 42, limit: 300 })).toBe("42 / 300");
  });

  it("sanitizes errors so tokens, URLs, and stack traces never leak", () => {
    expect(sanitizeCloudStatusError("Нет связи с Jarvis Cloud. Проверьте подключение к интернету.")).toBe(
      "Нет связи с Jarvis Cloud. Проверьте подключение к интернету.",
    );
    expect(sanitizeCloudStatusError("Bearer j1.abc.def failed")).not.toContain("j1.abc.def");
    expect(sanitizeCloudStatusError("GET https://jarvis-cloud.credo-x5.workers.dev/v1/status failed")).not.toContain(
      "workers.dev",
    );
    expect(sanitizeCloudStatusError("Error\n    at foo (bar.ts:1:2)")).not.toContain("bar.ts");
  });
});
