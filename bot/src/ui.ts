// Pieces of a screen: rich-message HTML (Bot API 10.1+) and inline buttons.
import type { Emoji } from "./emoji";
import type { Json } from "./telegram";

export type Lang = "ru" | "en";
export type Scene =
  | "home"
  | "download"
  | "news"
  | "skills"
  | "help"
  | "feedback"
  | "sent"
  | "think"
  | "reply"
  | "settings"
  | "tickets"
  | "admin";

export type FileKind = "photo" | "video" | "animation" | "document" | "audio" | "voice_note";
export interface Attachment {
  kind: FileKind;
  id: string;
}

export type Style = "primary" | "success" | "danger";
export type Button = Json & { text: string };

export interface Screen {
  scene: Scene;
  html: string;
  keys: Button[][];
  files?: Attachment[];
}

export const esc = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

export const btn = (text: string, data: string, style?: Style, icon?: Emoji): Button => ({
  text,
  callback_data: data,
  ...(style && { style }),
  ...(icon && { icon }),
});
export const link = (text: string, url: string, style?: Style): Button => ({ text, url, ...(style && { style }) });
export const copyBtn = (text: string, value: string): Button => ({ text, copy_text: { text: value }, icon: "laptop" });

export const details = (title: string, body: string, open = false) =>
  `<details${open ? " open" : ""}><summary>${title}</summary>${body}</details>`;

export function table(head: string[], rows: string[][]): string {
  const row = (cells: string[], tag: string) => `<tr>${cells.map((c) => `<${tag}>${c}</${tag}>`).join("")}</tr>`;
  return `<table bordered striped>${row(head, "th")}${rows.map((r) => row(r, "td")).join("")}</table>`;
}

const LOCALE = { ru: "ru-RU", en: "en-GB" } as const;
/** A date the reader's Telegram shows in their own zone and format. */
export function when(ms: number, lang: Lang, format = "D"): string {
  const plain = new Date(ms).toLocaleDateString(LOCALE[lang], {
    day: "numeric",
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  });
  return `<tg-time unix="${Math.floor(ms / 1000)}" format="${format}">${plain}</tg-time>`;
}

const paragraphs = (text: string) => esc(text.trim()).replace(/\r?\n/g, "<br>");
export const quote = (text: string, cite = "") =>
  `<blockquote${text.length > 500 ? " expandable" : ""}>${paragraphs(text)}${cite && `<cite>${cite}</cite>`}</blockquote>`;

/** Text cut at a word, never in the middle of a surrogate pair. */
export function cut(text: string, max: number): string {
  if (text.length <= max) return text;
  const head = text.slice(0, max - 1).replace(/[\uD800-\uDBFF]$/, "");
  const space = head.lastIndexOf(" ");
  return `${space > max * 0.6 ? head.slice(0, space) : head}…`;
}

/** The little Markdown a model writes -> safe rich HTML. */
export function mdToHtml(md: string): string {
  const inline = (s: string) =>
    esc(s)
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
      .replace(/\*\*/g, "")
      .replace(/\[([^\]]+)\]\((https:\/\/[^\s)]+)\)/g, '<a href="$2">$1</a>')
      .replace(/\s+[—–]\s+/g, " - ");
  const out: string[] = [];
  let list = null as { tag: string; items: string[] } | null;
  const flush = () => {
    if (list) out.push(`<${list.tag}>${list.items.map((i) => `<li>${i}</li>`).join("")}</${list.tag}>`);
    list = null;
  };
  for (const raw of md.split(/\r?\n/)) {
    const line = raw.trim();
    const bullet = line.match(/^[-*•]\s+(.+)/);
    const number = line.match(/^\d+[.)]\s+(.+)/);
    const item = bullet?.[1] ?? number?.[1];
    if (item) {
      const tag = bullet ? "ul" : "ol";
      if (list?.tag !== tag) flush();
      list ??= { tag, items: [] };
      list.items.push(inline(item));
      continue;
    }
    flush();
    if (!line || /^(-{3,}|```.*)$/.test(line)) continue;
    const heading = line.match(/^#{1,6}\s+(.+)/);
    out.push(heading ? `<p><b>${inline(heading[1] ?? "").replace(/<\/?b>/g, "")}</b></p>` : `<p>${inline(line)}</p>`);
  }
  flush();
  return out.join("");
}
