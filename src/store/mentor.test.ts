import { invoke } from "@tauri-apps/api/core";
import { afterEach, describe, expect, it, vi } from "vitest";
import { daysRu, type MentorState, minutesRu, useMentor } from "./mentor";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));

const base: MentorState = {
  guard: true,
  xpTotal: 280,
  level: 2,
  levelName: "Ученик",
  levelFrom: 100,
  levelTo: 300,
  todayXp: 40,
  goalXp: 50,
  streak: 4,
  bestStreak: 4,
  short: { usedSec: 0, limitSec: 600 },
  youtube: { usedSec: 0, limitSec: 1800 },
  earnedSec: 0,
  strict: null,
  watching: null,
  closesToday: 0,
  focusMinToday: 0,
  week: [{ date: "2026-11-23", xp: 40, shortMin: 0, focusMin: 0, growth: false }],
  ifThen: "",
  tracks: [],
};

describe("mentor words", () => {
  it("speaks Russian plurals", () => {
    expect([1, 2, 5, 11, 21, 22, 25].map(minutesRu)).toEqual([
      "1 минута",
      "2 минуты",
      "5 минут",
      "11 минут",
      "21 минута",
      "22 минуты",
      "25 минут",
    ]);
    expect([1, 3, 5, 12].map(daysRu)).toEqual(["1 день", "3 дня", "5 дней", "12 дней"]);
  });
});

describe("useMentor async state and MentorPanel recovery", () => {
  afterEach(() => {
    vi.clearAllMocks();
    vi.unstubAllGlobals();
    useMentor.setState({ state: null, status: "loading", error: null });
  });

  it("records mentor_state error status and recovers on retry", async () => {
    vi.stubGlobal("window", { __TAURI_INTERNALS__: {} });
    useMentor.setState({ state: null, status: "loading", error: null });

    vi.mocked(invoke).mockRejectedValueOnce(new Error("База данных занята"));
    await useMentor.getState().refresh();

    expect(useMentor.getState().status).toBe("error");
    expect(useMentor.getState().error).toBe("База данных занята");
    expect(useMentor.getState().state).toBeNull();

    vi.mocked(invoke).mockResolvedValueOnce(base);
    await useMentor.getState().refresh();

    expect(useMentor.getState().status).toBe("ready");
    expect(useMentor.getState().error).toBeNull();
    expect(useMentor.getState().state).toEqual(base);
  });
});
