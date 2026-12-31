import { describe, expect, it } from "vitest";
import { ACTIONS, compose, matchActions, mentionLabel, tokenAt } from "./tokens";

describe("the island's chat line", () => {
  it("opens actions only at the start and targets only at a word", () => {
    expect(tokenAt("/сн", 3)).toEqual({ kind: "/", query: "сн", from: 0, to: 3 });
    expect(tokenAt("да/нет", 6)).toBeNull();
    expect(tokenAt("закрой @fig", 11)).toEqual({ kind: "@", query: "fig", from: 7, to: 11 });
    expect(tokenAt("почта a@b.ru", 12)).toBeNull();
    expect(tokenAt("закрой @fig и", 7)).toBeNull();
    // Picked already: the words after it are plain words.
    expect(tokenAt("на @монитор 2 и", 15, ["монитор 2"])).toBeNull();
    expect(tokenAt("на @монитор 2", 13, ["Figma"])?.query).toBe("монитор 2");
  });

  it("finds actions by their own name first, then by other words", () => {
    expect(matchActions(ACTIONS, "")).toHaveLength(ACTIONS.length);
    expect(matchActions(ACTIONS, "на").map((a) => a.id)).toEqual(expect.arrayContaining(["find", "remind"]));
    expect(matchActions(ACTIONS, "скрин")[0]!.id).toBe("shot");
    expect(matchActions(ACTIONS, "screenshot")[0]!.id).toBe("shot");
    expect(matchActions(ACTIONS, "запиши")[0]!.id).toBe("show");
    expect(matchActions(ACTIONS, "ъъ")).toEqual([]);
  });

  it("has one job per action and no repeated names", () => {
    expect(new Set(ACTIONS.map((a) => a.name)).size).toBe(ACTIONS.length);
    for (const a of ACTIONS) expect(a.say && a.write, a.id).toBeFalsy();
  });

  it("sends words without the sign and what they point at", () => {
    const window = { kind: "window" as const, label: "Figma", hwnd: 7 };
    const longer = { kind: "window" as const, label: "Figma макет", hwnd: 8 };
    const monitor = { kind: "monitor" as const, label: "монитор 2" };
    expect(compose("перенеси @Figma макет на @монитор 2 ", [window, longer, monitor]).text).toBe(
      "перенеси «Figma макет» на монитор 2",
    );
    const erased = compose("открой @монитор 2", [window, monitor]);
    expect(erased.windows).toEqual([]);
    const file = { kind: "file" as const, label: "отчёт.pdf", path: "C:/отчёт.pdf" };
    expect(compose("перескажи @отчёт.pdf", [file])).toEqual({
      text: "перескажи «отчёт.pdf»",
      windows: [],
      files: ["C:/отчёт.pdf"],
    });
  });

  it("cuts long window titles", () => {
    expect(mentionLabel("a@b  c")).toBe("a b c");
    expect(mentionLabel("x".repeat(60))).toHaveLength(32);
  });
});
