import { describe, expect, it } from "vitest";
import { isBackdropClick } from "./ModalDialog";

async function readText(relativePath: string): Promise<string> {
  const mod = "node:fs";
  const fs = (await import(/* @vite-ignore */ mod)) as {
    readFileSync: (path: URL, encoding: "utf8") => string;
  };
  return fs.readFileSync(new URL(relativePath, import.meta.url), "utf8");
}

function parseCssVars(css: string): Record<string, string> {
  const vars: Record<string, string> = {};
  for (const match of css.matchAll(/--([a-z0-9-]+)\s*:\s*([^;]+);/gi)) {
    const name = match[1];
    const value = match[2];
    if (name && value) {
      vars[`--${name}`] = value.trim();
    }
  }
  return vars;
}

function resolveColor(value: string, vars: Record<string, string>): string {
  let cur = value.trim();
  for (let i = 0; i < 6; i++) {
    const m = cur.match(/^var\((--[a-z0-9-]+)\)$/i);
    const key = m?.[1];
    if (!key) break;
    cur = vars[key] ?? cur;
  }
  return cur;
}

function relativeLuminance(hex: string): number {
  const clean = hex.replace("#", "");
  const full =
    clean.length === 3
      ? clean
          .split("")
          .map((c) => c + c)
          .join("")
      : clean;
  const r = parseInt(full.slice(0, 2), 16) / 255;
  const g = parseInt(full.slice(2, 4), 16) / 255;
  const b = parseInt(full.slice(4, 6), 16) / 255;
  const lin = (c: number) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

function contrastRatio(hexA: string, hexB: string): number {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

describe("ModalDialog.isBackdropClick", () => {
  const rect = { left: 100, right: 500, top: 80, bottom: 400 };

  it("returns false for clicks inside or on the dialog border", () => {
    expect(isBackdropClick(100, 80, rect)).toBe(false);
    expect(isBackdropClick(300, 200, rect)).toBe(false);
    expect(isBackdropClick(500, 400, rect)).toBe(false);
  });

  it("returns true for clicks outside the dialog bounds", () => {
    expect(isBackdropClick(99, 200, rect)).toBe(true);
    expect(isBackdropClick(501, 200, rect)).toBe(true);
    expect(isBackdropClick(300, 79, rect)).toBe(true);
    expect(isBackdropClick(300, 401, rect)).toBe(true);
  });
});

describe("WCAG 2.2 focus tokens and contrast", () => {
  it("achieves at least 3.0:1 contrast for task rings and focus ring against graphite-1 and graphite-2", async () => {
    const tokensCss = await readText("../styles/tokens.css");
    const vars = parseCssVars(tokensCss);
    const g1Raw = vars["--graphite-1"];
    const g2Raw = vars["--graphite-2"];
    expect(g1Raw).toBeDefined();
    expect(g2Raw).toBeDefined();
    const g1 = resolveColor(g1Raw!, vars);
    const g2 = resolveColor(g2Raw!, vars);

    for (const token of [
      "--ring-blue",
      "--ring-amber",
      "--ring-coral",
      "--ring-emerald",
      "--ring-violet",
      "--focus-ring-color",
    ]) {
      const raw = vars[token];
      expect(raw, `token ${token} should be defined`).toBeDefined();
      const color = resolveColor(raw!, vars);
      expect(contrastRatio(color, g1), `${token} (${color}) vs --graphite-1 (${g1})`).toBeGreaterThanOrEqual(3.0);
      expect(contrastRatio(color, g2), `${token} (${color}) vs --graphite-2 (${g2})`).toBeGreaterThanOrEqual(3.0);
    }
  });

  it("keeps the words of the chat and the settings readable on the brightest and the bluest sky", async () => {
    const day = parseCssVars(await readText("../styles/daylight.css"));
    const night = parseCssVars(await readText("../styles/night.css"));
    // The words lie on the ground of `sky.css` and on its wide pale spots.
    const grounds = [day, day, night, night];
    for (const [i, sky] of ["#fcfcff", "#d3dcff", "#0e1016", "#1b2140"].entries()) {
      const vars = grounds[i]!;
      for (const token of ["--text-1", "--text-2", "--text-3", "--text-4", "--live-hi", "--ok-hi", "--danger-hi"]) {
        if (!vars[token]) continue;
        expect(contrastRatio(vars[token]!, sky), `${token} on ${sky}`).toBeGreaterThanOrEqual(4.5);
      }
      expect(contrastRatio(vars["--focus-ring-color"]!, sky)).toBeGreaterThanOrEqual(3);
    }
  });

  it("achieves at least 3.0:1 contrast for #waitModal email focus color on #ffffff", async () => {
    const siteCss = await readText("../../site/public/styles.css");
    const vars = parseCssVars(siteCss);
    const focusRule = siteCss.match(/\.modal-form input\[type="email"\]:focus\s*\{[^}]*\}/);
    expect(focusRule).not.toBeNull();
    const colorMatch = focusRule![0].match(/var\((--[a-z0-9-]+)\)|#[0-9a-f]{3,6}/i);
    expect(colorMatch).not.toBeNull();
    const focusColor = resolveColor(colorMatch![0], vars);
    expect(contrastRatio(focusColor, "#ffffff")).toBeGreaterThanOrEqual(3.0);
  });

  it("applies shared focus-visible rules to all interactive selectors and reveals focused action buttons", async () => {
    const [baseCss, shelfCss, workspaceCss, plannerCss, siteCss] = await Promise.all([
      readText("../styles/base.css"),
      readText("../island/views/shelf.css"),
      readText("../workspace/workspace.css"),
      readText("../planner/planner.css"),
      readText("../../site/public/styles.css"),
    ]);

    for (const sel of [
      "button:focus-visible",
      "input:focus-visible",
      "textarea:focus-visible",
      "select:focus-visible",
      "a:focus-visible",
      "[tabindex]:focus-visible",
    ]) {
      expect(baseCss).toContain(sel);
    }
    expect(shelfCss).toContain(".shelf-tile:focus-within .shelf-tile-actions");
    expect(workspaceCss).toContain(".msg-assistant:focus-within .msg-actions");
    expect(plannerCss).toContain(".pl-cal input:focus-visible + .pl-cal-box");
    expect(siteCss).toMatch(/\.island\.big\s*~\s*\.top\s+\.nav\s*\{[^}]*visibility:\s*hidden/);
  });
});
