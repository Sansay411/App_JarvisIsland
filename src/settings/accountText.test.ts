import { describe, expect, it } from "vitest";
import { limitText, planLabel } from "./accountText";
import { pickAccount } from "./settingsMode";

describe("account cards", () => {
  it("names plans and limit windows", () => {
    expect(planLabel("plus")).toBe("План Plus");
    expect(planLabel("unknown")).toBe("");
    expect(limitText({ usedPercent: 24, windowMins: 300 })).toBe("за 5 ч использовано 24%");
    expect(limitText({ usedPercent: 7, windowMins: 10080 })).toBe("за неделю использовано 7%");
    expect(limitText({ usedPercent: 1.4 })).toBe("использовано 1%");
  });

  it("switches the model without touching backups", () => {
    const presets = [{ id: "chatgpt", defaultModel: "gpt-6.3-astra" }];
    const provider = {
      preset: "auto",
      baseUrl: "https://old",
      model: "x",
      visionModel: "y",
      temperature: 0.3,
      fallbacks: [{ preset: "jarvis-cloud", model: "deepseek-flash" }],
    };
    const next = pickAccount(provider, "chatgpt", presets);
    expect(next).toMatchObject({ preset: "chatgpt", baseUrl: "", model: "gpt-6.3-astra", visionModel: "" });
    // Installs without a mode keep it that way, with their cloud backup.
    expect(next.mode).toBeUndefined();
    expect(next.fallbacks).toEqual(provider.fallbacks);
    expect(pickAccount({ ...provider, mode: "cloud" }, "chatgpt", presets).mode).toBe("own");
  });
});
