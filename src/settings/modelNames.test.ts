import { describe, expect, it } from "vitest";
import { modelName, presetCard } from "./modelNames";

describe("names on the blocks", () => {
  it("reads ids the way people say them", () => {
    expect(modelName("claude-opus-5-6").name).toBe("Claude Opus 5.6");
    expect(modelName("gpt-6.3-astra").name).toBe("GPT-6.3 Astra");
    expect(modelName("gemini-helium-low").name).toBe("Gemini Helium Low");
  });
  it("leaves an unknown id alone", () => {
    expect(modelName("qwen2.5vl:7b")).toEqual({ name: "qwen2.5vl:7b", about: undefined });
    expect(presetCard({ id: "new", label: "Новый" })).toEqual({ name: "Новый" });
  });
});
