// Minimal, safe Markdown for assistant replies: headings, paragraphs, lists,
// fenced code, inline code, bold, italic, and safe http/https links. Produces
// React elements only — never raw HTML — because model output is untrusted.

import { Fragment, memo, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { hasTauri } from "../lib/workspace-ipc";

export function safeHttpUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  try {
    const parsed = new URL(trimmed);
    if (parsed.protocol === "http:" || parsed.protocol === "https:") {
      return parsed.href;
    }
    return null;
  } catch {
    return null;
  }
}

function inline(text: string, keyBase: string): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /(`[^`]+`|\[[^\]\n]+\]\([^\s)]+\)|\*\*[^*]+\*\*|\*[^*\s][^*]*[^*\s]\*|\*[^*\s]\*)/g;
  let last = 0;
  let i = 0;
  for (let m = re.exec(text); m !== null; m = re.exec(text)) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const tok = m[0];
    if (tok.startsWith("`")) {
      out.push(<code key={`${keyBase}c${i++}`}>{tok.slice(1, -1)}</code>);
    } else if (tok.startsWith("[")) {
      const linkMatch = /^\[([^\]\n]+)\]\(([^\s)]+)\)$/.exec(tok);
      const href = linkMatch ? safeHttpUrl(linkMatch[2]!) : null;
      if (linkMatch && href) {
        const label = linkMatch[1]!;
        out.push(
          <a
            key={`${keyBase}a${i++}`}
            className="md-link"
            href={href}
            target="_blank"
            rel="noopener noreferrer"
            onClick={(e) => {
              if (hasTauri()) {
                e.preventDefault();
                void invoke("open_url", { url: href }).catch(() => {});
              }
            }}
          >
            {label}
          </a>,
        );
      } else {
        out.push(tok);
      }
    } else if (tok.startsWith("**")) {
      out.push(<strong key={`${keyBase}b${i++}`}>{tok.slice(2, -2)}</strong>);
    } else {
      out.push(<em key={`${keyBase}i${i++}`}>{tok.slice(1, -1)}</em>);
    }
    last = m.index + tok.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

export const Markdown = memo(function Markdown({ text }: { text: string }) {
  const blocks: ReactNode[] = [];
  const parts = text.split(/```/);
  parts.forEach((part, pi) => {
    if (pi % 2 === 1) {
      const nl = part.indexOf("\n");
      const body = nl >= 0 ? part.slice(nl + 1) : part;
      blocks.push(
        // biome-ignore lint/suspicious/noArrayIndexKey: static positional list/grid where order never changes
        <pre key={`p${pi}`} className="md-code">
          <code>{body.replace(/\n$/, "")}</code>
        </pre>,
      );
      return;
    }
    const lines = part.split("\n");
    let para: string[] = [];
    let list: { ordered: boolean; items: string[] } | null = null;
    const flushPara = () => {
      if (para.length) {
        const k = `t${pi}-${blocks.length}`;
        blocks.push(
          <p key={k}>
            {para.map((l, li) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: static positional list/grid where order never changes
              <Fragment key={li}>
                {li > 0 && <br />}
                {inline(l, `${k}-${li}`)}
              </Fragment>
            ))}
          </p>,
        );
        para = [];
      }
    };
    const flushList = () => {
      if (list) {
        const k = `l${pi}-${blocks.length}`;
        // biome-ignore lint/suspicious/noArrayIndexKey: static positional list/grid where order never changes
        const items = list.items.map((it, ii) => <li key={ii}>{inline(it, `${k}-${ii}`)}</li>);
        blocks.push(list.ordered ? <ol key={k}>{items}</ol> : <ul key={k}>{items}</ul>);
        list = null;
      }
    };
    for (const raw of lines) {
      const line = raw.trimEnd();
      const heading = /^(#{1,3})\s+(.+)$/.exec(line.trim());
      const ul = /^\s*[-*•]\s+(.*)$/.exec(line);
      const ol = /^\s*\d+[.)]\s+(.*)$/.exec(line);
      if (heading) {
        flushPara();
        flushList();
        const level = heading[1]!.length;
        const k = `h${pi}-${blocks.length}`;
        const content = inline(heading[2]!.trim(), k);
        if (level === 1) blocks.push(<h1 key={k} className="md-h1">{content}</h1>);
        else if (level === 2) blocks.push(<h2 key={k} className="md-h2">{content}</h2>);
        else blocks.push(<h3 key={k} className="md-h3">{content}</h3>);
      } else if (ul || ol) {
        flushPara();
        const ordered = !!ol;
        if (!list || list.ordered !== ordered) {
          flushList();
          list = { ordered, items: [] };
        }
        list.items.push((ul ?? ol)![1] ?? "");
      } else if (line.trim() === "") {
        flushPara();
        flushList();
      } else {
        flushList();
        para.push(line.replace(/^#{1,6}\s+/, ""));
      }
    }
    flushPara();
    flushList();
  });
  return <div className="md">{blocks}</div>;
});
