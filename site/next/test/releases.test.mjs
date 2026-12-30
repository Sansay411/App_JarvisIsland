import { describe, expect, it, vi } from "vitest";
import { compareVersions, fromManifest, loadReleases, normalize, parseNotes } from "../lib/releases.mjs";
import { fields, historyHtml, notesHtml } from "../src/release-view.js";

const base = "https://github.com/Sansay411/App_JarvisIsland/releases";
const asset = (v, name, extra = {}) => ({ name, size: 18_313_216, browser_download_url: `${base}/download/v${v}/${name}`, ...extra });
const release = (v, extra = {}) => ({
  tag_name: `v${v}`,
  published_at: "2026-12-29T11:37:33Z",
  html_url: `${base}/tag/v${v}`,
  body: "### Остров\n- **Две вкладки.** Остались «Обзор» и «Полка».\n",
  assets: [
    asset(v, `Jarvis-${v}-Setup.exe`, { digest: `sha256:${"a".repeat(64)}` }),
    asset(v, `Jarvis_${v}_x64-setup.exe`),
    asset(v, "jarvis-portable.exe"),
    asset(v, `Jarvis_${v}_aarch64.app.tar.gz`),
    asset(v, `Jarvis_${v}_aarch64.dmg`),
    asset(v, `Jarvis_${v}_x64.dmg`),
  ],
  ...extra,
});
const json = (body, status = 200) => new Response(JSON.stringify(body), { status });

describe("releases", () => {
  it("picks one file per platform and its checksum", () => {
    const r = normalize(release("0.14.0"));
    expect(Object.fromEntries(Object.entries(r.files).map(([k, f]) => [k, f.name]))).toEqual({
      windows: "Jarvis-0.14.0-Setup.exe",
      portable: "jarvis-portable.exe",
      "mac-arm": "Jarvis_0.14.0_aarch64.dmg",
      "mac-intel": "Jarvis_0.14.0_x64.dmg",
    });
    expect(r.files.windows.sha256).toBe("a".repeat(64));
  });

  it("skips drafts, prereleases, releases still uploading and foreign links", () => {
    expect(normalize(release("1.0.0", { draft: true }))).toBeNull();
    expect(normalize(release("1.0.0", { prerelease: true }))).toBeNull();
    expect(normalize(release("1.0.0", { assets: [] }))).toBeNull();
    const evil = { name: "Jarvis-1.0.0-Setup.exe", size: 1, browser_download_url: "https://evil.example/a.exe" };
    expect(normalize(release("1.0.0", { assets: [evil] }))).toBeNull();
  });

  it("sorts by version, not by text", async () => {
    const list = await loadReleases({ fetcher: async () => json([release("0.9.0"), release("0.14.0"), release("0.10.1")]) });
    expect(list.map((r) => r.version)).toEqual(["0.14.0", "0.10.1", "0.9.0"]);
    expect(compareVersions("0.9.0", "0.14.0")).toBeLessThan(0);
  });

  it("falls back to the updater manifest when the API is rate limited", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const fetcher = async (url) =>
      url.includes("api.github.com") ? json({}, 403) : json({ version: "0.14.0", pub_date: "2026-12-29T11:37:33Z", notes: "" });
    const [r] = await loadReleases({ fetcher });
    expect(r.files["mac-arm"].url).toBe(`${base}/download/v0.14.0/Jarvis_0.14.0_aarch64.dmg`);
    await expect(loadReleases({ fetcher: async () => json({}, 500) })).rejects.toThrow();
    expect(() => fromManifest({ version: "../x" })).toThrow();
  });

  it("turns notes into plain text and drops the checksums", () => {
    const notes = parseNotes("### Голос\n- **Два [движка](http://x).** Быстро — `tts`\n\n<details>\n- мусор");
    expect(notes).toEqual([{ title: "Голос", items: [{ lead: "Два движка.", text: "Быстро - tts" }] }]);
  });

  it("escapes everything it renders", () => {
    const list = [normalize(release("0.14.0")), normalize(release("0.13.0"))];
    list[0].notes = [{ title: "<b>", items: [{ lead: "", text: '"<img>' }] }];
    list[1].notes = [{ title: "<i>", items: [] }];
    const t = { version: "Версия", free: "бесплатно", mb: "МБ", shaElsewhere: "" };
    expect(notesHtml(list)).not.toMatch(/<b>|<img>/);
    expect(historyHtml(list, t, "ru")).not.toContain("<i>");
    expect(fields(list, t, "ru").meta).toBe("Версия 0.14.0, 18 МБ, бесплатно");
    expect(fields(list, t, "ru").date).toBe("29 декабря 2026");
  });
});
