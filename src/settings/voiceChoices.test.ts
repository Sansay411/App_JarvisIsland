import { describe, expect, it } from "vitest";
import { activeRecogniser, isVoiceChosen, OFFLINE_VOICES, ONLINE_VOICES, voiceName } from "./voiceChoices";

describe("voice choices", () => {
  it("marks exactly one voice for every saved setting", () => {
    const all = [...ONLINE_VOICES, ...OFFLINE_VOICES].map((v) => v.id);
    const chosen = (value: string, offline = false) => all.filter((id) => isVoiceChosen(id, value, offline));
    expect(chosen("")).toEqual(["edge:ru-RU-DmitryNeural"]);
    expect(chosen("edge:ru-RU-SvetlanaNeural")).toEqual(["edge:ru-RU-SvetlanaNeural"]);
    expect(chosen("local:auto")).toEqual(["supertonic-3:6"]);
    // Local mode never shows an online voice as the one that speaks.
    expect(chosen("edge:ru-RU-SvetlanaNeural", true)).toEqual(["supertonic-3:6"]);
    expect(chosen("supertonic-3:0", true)).toEqual(["supertonic-3:0"]);
  });

  it("names voices, including a speaker picked in an earlier version", () => {
    expect(voiceName("")).toBe("Дмитрий");
    expect(voiceName("local:auto")).toBe("Мужской, на компьютере");
    expect(voiceName("supertonic-3:3")).toBe("Supertonic, голос 4");
  });

  it("falls back to the downloaded recogniser", () => {
    expect(activeRecogniser("tinyasr", () => true)).toBe("tinyasr");
    expect(activeRecogniser("tinyasr", (id) => id === "gigaam-v4")).toBe("gigaam-v4");
    expect(activeRecogniser("gigaam-v4", () => false)).toBeNull();
  });
});
