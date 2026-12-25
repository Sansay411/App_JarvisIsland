import { describe, expect, it } from "vitest";
import {
  clampGain,
  formatDb,
  formatGain,
  type MicMeter,
  meterFraction,
  nextMeterDisplay,
  phasePrompt,
  snrWord,
  testProgress,
} from "./micLevels";

describe("micLevels", () => {
  it("maps levels onto the meter and clamps the ends", () => {
    expect(meterFraction(-75)).toBe(0);
    expect(meterFraction(-5)).toBe(1);
    expect(meterFraction(-40)).toBeCloseTo(0.5);
    expect(meterFraction(-120)).toBe(0);
    expect(meterFraction(6)).toBe(1);
    expect(meterFraction(Number.NaN)).toBe(0);
  });

  it("formats decibels the Russian way", () => {
    expect(formatDb(-32.4)).toBe("−32 дБ");
    expect(formatDb(-95)).toBe("н/д");
    expect(formatGain(17.6)).toBe("+18 дБ");
    expect(formatGain(-4.2)).toBe("−4 дБ");
    expect(formatGain(0.3)).toBe("0 дБ");
  });

  it("keeps manual sensitivity within -6…+30 dB", () => {
    expect(clampGain(45)).toBe(30);
    expect(clampGain(-20)).toBe(-6);
    expect(clampGain(12.4)).toBe(12);
    expect(clampGain(Number.NaN)).toBe(0);
  });

  it("walks through the test phases", () => {
    expect(phasePrompt("silence")).toContain("Помолчите");
    expect(phasePrompt("speech")).toContain("Джарвис, какая сегодня погода");
    expect(testProgress("silence", 1)).toBeCloseTo(2 / 6.5);
    expect(testProgress("speech", 0.5)).toBeGreaterThan(testProgress("silence", 1));
    expect(testProgress("analyzing", 0)).toBe(1);
    expect(testProgress("idle", 0.7)).toBe(0);
  });

  it("names the signal-to-noise ratio", () => {
    expect(snrWord(30)).toBe("отлично");
    expect(snrWord(12)).toBe("терпимо");
    expect(snrWord(4)).toBe("мало");
  });

  it("reuses the previous discrete meter snapshot when displayed values are unchanged", () => {
    const base: MicMeter = {
      db: -42.2,
      floorDb: -61.3,
      gainDb: 14.1,
      speech: false,
      device: "USB Mic",
      error: null,
    };

    const first = nextMeterDisplay(null, base);
    expect(first).toEqual({
      device: "USB Mic",
      error: null,
      speech: false,
      dbText: "−42 дБ",
      floorText: "−61 дБ",
      gainText: "+14 дБ",
      ariaNow: -42,
    });

    // Sub-dB fluctuations that round to the same integers keep the exact same reference
    const sameRef = nextMeterDisplay(first, {
      ...base,
      db: -42.4,
      floorDb: -60.7,
      gainDb: 14.4,
    });
    expect(sameRef).toBe(first);

    // Changing any discrete field produces a new snapshot
    const dbChanged = nextMeterDisplay(first, { ...base, db: -41.2 });
    expect(dbChanged).not.toBe(first);
    expect(dbChanged.dbText).toBe("−41 дБ");
    expect(dbChanged.ariaNow).toBe(-41);

    const floorChanged = nextMeterDisplay(first, { ...base, floorDb: -59.8 });
    expect(floorChanged).not.toBe(first);
    expect(floorChanged.floorText).toBe("−60 дБ");

    const gainChanged = nextMeterDisplay(first, { ...base, gainDb: 15.1 });
    expect(gainChanged).not.toBe(first);
    expect(gainChanged.gainText).toBe("+15 дБ");

    const speechChanged = nextMeterDisplay(first, { ...base, speech: true });
    expect(speechChanged).not.toBe(first);
    expect(speechChanged.speech).toBe(true);

    const deviceChanged = nextMeterDisplay(first, { ...base, device: "Headset" });
    expect(deviceChanged).not.toBe(first);
    expect(deviceChanged.device).toBe("Headset");

    const errorChanged = nextMeterDisplay(first, { ...base, error: "Нет доступа" });
    expect(errorChanged).not.toBe(first);
    expect(errorChanged.error).toBe("Нет доступа");

    // Repeated NaN payloads keep the same reference
    const nanFirst = nextMeterDisplay(null, { ...base, db: Number.NaN });
    expect(nextMeterDisplay(nanFirst, { ...base, db: Number.NaN })).toBe(nanFirst);
  });
});
