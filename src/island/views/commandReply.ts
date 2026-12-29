// What the island's command line shows as the answer to a command.

import type { ChatItem } from "../../store/agent";

/** The newest answer or error that appeared after position `from`. */
export function replySince(items: ChatItem[], from: number): string | null {
  for (let i = items.length - 1; i >= from; i--) {
    const it = items[i]!;
    if (it.kind === "notice") return it.text;
    if (it.kind === "assistant" && it.text.trim()) return it.text;
  }
  return null;
}

/** One line of plain text out of a Markdown answer. */
export function plainReply(text: string): string {
  return text
    .replace(/```[\s\S]*?```/g, " код ")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__|\*|`|^#{1,6}\s+|^\s*>\s?)/gm, "")
    .replace(/\s+/g, " ")
    .trim();
}
