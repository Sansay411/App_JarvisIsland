import { describe, expect, it } from "vitest";
import { offlineVoiceAfterPackDownload, offlineVoiceDownloadCompleted } from "./offlineVoice";

describe("offline voice after pack download", () => {
  it("upgrades fallback and cloud voices to Supertonic only for offline profiles", () => {
    for (const fallback of ["piper-ru-ruslan", "windows:Microsoft Dmitry", "sapi:0", "edge:ru-RU-DmitryNeural", ""]) {
      expect(offlineVoiceAfterPackDownload("jarvis-qwen3.5:2b", fallback, "supertonic-3:6")).toBe("supertonic-3:6");
    }
    expect(offlineVoiceAfterPackDownload("jarvis-qwen3.5:2b", "supertonic-3:1", "supertonic-3:6")).toBe(
      "supertonic-3:1",
    );
    expect(offlineVoiceAfterPackDownload("qwen3.5:2b", "piper-ru-ruslan", "supertonic-3:6")).toBe("piper-ru-ruslan");
    expect(offlineVoiceAfterPackDownload("jarvis-qwen3.5:2b", "piper-ru-ruslan", undefined)).toBe("piper-ru-ruslan");
  });
});

describe("offline voice download completion", () => {
  it("follows Supertonic itself or the end of a requested pack, never another asset", () => {
    expect(offlineVoiceDownloadCompleted("supertonic-3", "done", false)).toBe(true);
    expect(offlineVoiceDownloadCompleted("gigaam-v4", "done", true)).toBe(true);
    expect(offlineVoiceDownloadCompleted("gigaam-v4", "done", false)).toBe(false);
    expect(offlineVoiceDownloadCompleted("piper-ru-ruslan", "done", true)).toBe(false);
    expect(offlineVoiceDownloadCompleted("supertonic-3", "downloading", false)).toBe(false);
  });
});
