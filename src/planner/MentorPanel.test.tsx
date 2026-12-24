import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { MentorState, MentorStatus } from "../store/mentor";

const mockStore: {
  state: MentorState | null;
  status: MentorStatus;
  error: string | null;
  refresh: () => Promise<void>;
} = {
  state: null,
  status: "loading",
  error: null,
  refresh: vi.fn(() => Promise.resolve()),
};

vi.mock("../store/mentor", async () => {
  const actual = await vi.importActual<typeof import("../store/mentor")>("../store/mentor");
  return {
    ...actual,
    startMentorFeed: vi.fn(() => Promise.resolve()),
    useMentor: <T,>(selector: (s: typeof mockStore) => T) => selector(mockStore),
  };
});

import { MentorPanel } from "./MentorPanel";

describe("MentorPanel async recovery", () => {
  afterEach(() => {
    vi.clearAllMocks();
    mockStore.state = null;
    mockStore.status = "loading";
    mockStore.error = null;
  });

  it("renders a loading placeholder when mentor_state is loading instead of an empty aside", () => {
    mockStore.status = "loading";
    const html = renderToStaticMarkup(<MentorPanel now={new Date("2026-12-24T12:00:00")} />);
    expect(html).toContain("Наставник");
    expect(html).toContain("Загружаю данные наставника");
  });

  it("renders a retryable AsyncErrorBanner when mentor_state fails", () => {
    mockStore.status = "error";
    mockStore.error = "Нет ответа от службы";
    const html = renderToStaticMarkup(<MentorPanel now={new Date("2026-12-24T12:00:00")} />);
    expect(html).toContain('role="alert"');
    expect(html).toContain("Не удалось загрузить данные наставника");
    expect(html).toContain("Нет ответа от службы");
    expect(html).toContain("Повторить");
  });
});
