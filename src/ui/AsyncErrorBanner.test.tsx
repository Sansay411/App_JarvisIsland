import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { AsyncErrorBanner, sanitizeErrorDetail } from "./AsyncErrorBanner";

describe("AsyncErrorBanner", () => {
  it("renders localized Russian copy, alert role, and retry button", () => {
    const html = renderToStaticMarkup(
      <AsyncErrorBanner
        title="Не удалось загрузить ленту"
        detail="Соединение прервано"
        onRetry={vi.fn()}
      />,
    );
    expect(html).toContain('role="alert"');
    expect(html).toContain("Не удалось загрузить ленту");
    expect(html).toContain("Соединение прервано");
    expect(html).toContain("Повторить");
  });

  it("strips stack trace frames and caps detail length", () => {
    expect(sanitizeErrorDetail("Backend timeout\n    at invoke (ipc.ts:12:4)")).toBe("Backend timeout");
    expect(sanitizeErrorDetail("    at onlyStackFrame (foo.ts:1:1)")).toBeNull();
    const long = "x".repeat(220);
    const sanitized = sanitizeErrorDetail(long);
    expect(sanitized?.length).toBe(178);
    expect(sanitized?.endsWith("…")).toBe(true);
  });
});
