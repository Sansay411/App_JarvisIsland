import { describe, expect, it } from "vitest";
import { highlights, render, stable } from "./update-readme.mjs";

const release = (tag, date, extra = {}) => ({
  tag_name: tag,
  published_at: date,
  html_url: `https://example.test/${tag}`,
  body: "- **Две вкладки.** Остальное.\n- обычный пункт\n- **Номера:** кнопки.",
  assets: [{ name: `Jarvis-${tag.slice(1)}-Setup.exe`, size: 1048576, browser_download_url: `https://example.test/${tag}.exe` }],
  ...extra,
});

const readme = "a\n<!-- downloads:start -->\nold\n<!-- downloads:end -->\n<!-- news:start -->\n<!-- news:end -->\nz\n";

describe("update-readme", () => {
  it("skips drafts and pre-releases and puts the newest first", () => {
    const list = stable([
      release("v1.0.0", "2026-01-01T00:00:00Z"),
      release("v3.0.0", "2026-03-01T00:00:00Z", { draft: true }),
      release("v2.0.0", "2026-02-01T00:00:00Z"),
    ]);
    expect(list.map((r) => r.tag_name)).toEqual(["v2.0.0", "v1.0.0"]);
  });

  it("takes each bold lead with its first sentence", () => {
    expect(highlights(release("v1.0.0", "").body)).toEqual(["**Две вкладки**: Остальное.", "**Номера**: кнопки."]);
  });

  it("rewrites only the marked blocks and is stable on a second run", () => {
    const releases = [release("v2.0.0", "2026-02-01T00:00:00Z")];
    const once = render(readme, releases, "ru");
    expect(once).toContain("[Jarvis-2.0.0-Setup.exe](https://example.test/v2.0.0.exe) | 1,0 МБ");
    expect(once).not.toContain("old");
    expect(once.startsWith("a\n")).toBe(true);
    expect(once.endsWith("z\n")).toBe(true);
    expect(render(once, releases, "ru")).toBe(once);
  });

  it("fails loudly when a block is missing", () => {
    expect(() => render("no markers", [release("v1.0.0", "2026-01-01T00:00:00Z")], "en")).toThrow(/downloads/);
  });
});
