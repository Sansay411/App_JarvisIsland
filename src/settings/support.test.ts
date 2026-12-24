import { describe, expect, it } from "vitest";
import {
  buildIssueUrl,
  formatDiagnosticsSummary,
  formatUptime,
  GITHUB_NEW_ISSUE_URL,
  isLongTaskError,
  type DiagnosticsSnapshot,
} from "./support";

const SAMPLE_DIAG: DiagnosticsSnapshot = {
  uptimeSecs: 3725,
  trackerHz: 59.84,
  workingSetMb: 128.46,
  monitors: [
    {
      id: 1,
      name: "\\\\.\\DISPLAY1",
      primary: true,
      bounds: { x: 0, y: 0, width: 2560, height: 1440 },
      workArea: { x: 0, y: 0, width: 2560, height: 1400 },
      scale: 1.25,
    },
  ],
};

describe("settings support helpers", () => {
  it("formats uptime concisely in Russian", () => {
    expect(formatUptime(0)).toBe("0 с");
    expect(formatUptime(42)).toBe("42 с");
    expect(formatUptime(125)).toBe("2 мин 5 с");
    expect(formatUptime(3725)).toBe("1 ч 2 мин 5 с");
    expect(formatUptime(90061)).toBe("1 д 1 ч 1 мин");
  });

  it("formats diagnostics summary with version, OS, metrics, and monitors", () => {
    const text = formatDiagnosticsSummary(SAMPLE_DIAG, {
      appVersion: "0.13.0",
      osInfo: "windows (x86_64)",
    });
    expect(text).toContain("Версия Jarvis: 0.13.0");
    expect(text).toContain("ОС: windows (x86_64)");
    expect(text).toContain("1 ч 2 мин 5 с");
    expect(text).toContain("59.8 Гц");
    expect(text).toContain("128.5 МБ");
    expect(text).toContain("2560×1440 @ 125%");
    expect(text).toContain("(основной)");
  });

  it("builds a prefilled GitHub new-issue URL with app version and OS", () => {
    const url = buildIssueUrl({
      appVersion: "0.13.0",
      osInfo: "windows (x86_64)",
      diagnostics: SAMPLE_DIAG,
    });
    expect(url.startsWith(`${GITHUB_NEW_ISSUE_URL}?`)).toBe(true);
    const parsed = new URL(url);
    expect(parsed.searchParams.get("title")).toBe("[v0.13.0] ");
    const body = parsed.searchParams.get("body") ?? "";
    expect(body).toContain("0.13.0");
    expect(body).toContain("windows (x86_64)");
    expect(body).toContain("59.8 Гц");
    expect(body).toContain("128.5 МБ");
  });

  it("detects long or multiline task errors for collapse toggles", () => {
    expect(isLongTaskError("Краткая ошибка сети")).toBe(false);
    expect(isLongTaskError("Первая строка\nВторая строка")).toBe(true);
    expect(isLongTaskError("x".repeat(160))).toBe(true);
  });
});
