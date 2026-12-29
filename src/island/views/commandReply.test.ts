import { describe, expect, it } from "vitest";
import type { ChatItem } from "../../store/agent";
import { plainReply, replySince } from "./commandReply";

const user: ChatItem = { kind: "user", id: "u", text: "громче", attachments: [] };
const answer: ChatItem = { kind: "assistant", id: "a", turnId: "t", text: "Сделал громче.", streaming: false };

describe("replySince", () => {
  it("returns only what came after the command went out", () => {
    expect(replySince([answer], 1)).toBeNull();
    expect(replySince([answer, user], 1)).toBeNull();
    expect(replySince([answer, user, { ...answer, id: "b", text: "Готово." }], 1)).toBe("Готово.");
  });

  it("shows an error notice", () => {
    expect(replySince([user, { kind: "notice", id: "n", tone: "error", text: "Нет сети" }], 0)).toBe("Нет сети");
  });
});

describe("plainReply", () => {
  it("strips Markdown down to one line", () => {
    expect(plainReply("**Готово.**\nОткрыл [сайт](https://example.com) и `окно`")).toBe("Готово. Открыл сайт и окно");
  });
});
