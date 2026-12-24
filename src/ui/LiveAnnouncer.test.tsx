import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  LIVE_ANNOUNCER_CLEAR_MS,
  LiveAnnouncer,
  announce,
  clearAnnouncements,
  getLiveAnnouncerSnapshot,
  subscribeLiveAnnouncer,
  useLiveAnnouncer,
} from "./LiveAnnouncer";

describe("LiveAnnouncer", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    clearAnnouncements();
  });

  afterEach(() => {
    clearAnnouncements();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("renders persistent polite and assertive sr-only live regions", () => {
    const html = renderToStaticMarkup(<LiveAnnouncer />);
    expect(html).toContain('class="sr-only"');
    expect(html).toContain('role="status"');
    expect(html).toContain('aria-live="polite"');
    expect(html).toContain('aria-atomic="true"');
    expect(html).toContain('role="alert"');
    expect(html).toContain('aria-live="assertive"');
  });

  it("updates polite and assertive channels independently and reflects them in rendered markup", () => {
    announce("Настройки сохранены", "polite");
    expect(getLiveAnnouncerSnapshot()).toEqual({
      polite: "Настройки сохранены",
      assertive: "",
    });

    announce("Неверный ключ API", "assertive");
    expect(getLiveAnnouncerSnapshot()).toEqual({
      polite: "Настройки сохранены",
      assertive: "Неверный ключ API",
    });

    const html = renderToStaticMarkup(<LiveAnnouncer />);
    expect(html).toContain('data-live-announcer="polite">Настройки сохранены</div>');
    expect(html).toContain('data-live-announcer="assertive">Неверный ключ API</div>');
  });

  it("normalizes whitespace and ignores empty messages", () => {
    announce("   \n\t  ", "polite");
    expect(getLiveAnnouncerSnapshot()).toEqual({ polite: "", assertive: "" });

    announce("  Верно.\n  Отличная   работа  ", "polite");
    expect(getLiveAnnouncerSnapshot().polite).toBe("Верно. Отличная работа");
  });

  it("automatically clears stale text after LIVE_ANNOUNCER_CLEAR_MS", () => {
    announce("Ответ готов", "polite");
    expect(getLiveAnnouncerSnapshot().polite).toBe("Ответ готов");

    vi.advanceTimersByTime(LIVE_ANNOUNCER_CLEAR_MS - 1);
    expect(getLiveAnnouncerSnapshot().polite).toBe("Ответ готов");

    vi.advanceTimersByTime(1);
    expect(getLiveAnnouncerSnapshot().polite).toBe("");
    expect(renderToStaticMarkup(<LiveAnnouncer />)).toContain('data-live-announcer="polite"></div>');
  });

  it("clears and re-inserts identical consecutive messages on the next animation frame", () => {
    const frames: Array<FrameRequestCallback> = [];
    vi.stubGlobal("requestAnimationFrame", (cb: FrameRequestCallback) => {
      frames.push(cb);
      return frames.length;
    });
    vi.stubGlobal("cancelAnimationFrame", vi.fn());

    const observed: string[] = [];
    const unsubscribe = subscribeLiveAnnouncer(() => {
      observed.push(getLiveAnnouncerSnapshot().assertive);
    });

    announce("Ошибка подключения", "assertive");
    expect(getLiveAnnouncerSnapshot().assertive).toBe("Ошибка подключения");

    // Identical consecutive cue clears immediately and schedules re-insert on rAF.
    announce("Ошибка подключения", "assertive");
    expect(getLiveAnnouncerSnapshot().assertive).toBe("");
    expect(frames).toHaveLength(1);

    // Next animation frame re-inserts the exact message.
    frames[0]!(16);
    expect(getLiveAnnouncerSnapshot().assertive).toBe("Ошибка подключения");
    expect(observed).toEqual(["Ошибка подключения", "", "Ошибка подключения"]);

    unsubscribe();
  });

  it("exposes announce and clear through useLiveAnnouncer", () => {
    const api = useLiveAnnouncer();
    api.announce("Проверка микрофона", "polite");
    expect(getLiveAnnouncerSnapshot().polite).toBe("Проверка микрофона");
    api.clear();
    expect(getLiveAnnouncerSnapshot()).toEqual({ polite: "", assertive: "" });
  });
});
