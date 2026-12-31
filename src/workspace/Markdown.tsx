// Safe Markdown for replies: headings, paragraphs, nested lists and tasks,
// tables, quotes, code, bold, italic, struck out words and http/https links.
// Produces React elements only, never raw HTML: model output is untrusted. The
// text is cut into blocks in `markdownBlocks.ts`.

import { invoke } from "@tauri-apps/api/core";
import { Fragment, memo, type ReactNode, useEffect, useRef, useState } from "react";
import { hasTauri } from "../lib/workspace-ipc";
import { Icon } from "../ui/Icon";
import { type Block, type ListItem, parseBlocks } from "./markdownBlocks";
import "./markdown.css";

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

function Link({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a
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
      {children}
    </a>
  );
}

const TOKEN = new RegExp(
  [
    "```[^`]+```",
    "`[^`]+`",
    "\\[[^\\]\\n]+\\]\\([^\\s)]+\\)",
    "\\*\\*(?=\\S)(?:[^*]|\\*[^*]+\\*)+\\*\\*",
    "(?<![\\p{L}\\p{N}_])__(?=\\S)[^_]+__(?![\\p{L}\\p{N}_])",
    "~~(?=\\S)[^~]+~~",
    "\\*[^*\\s][^*]*[^*\\s]\\*|\\*[^*\\s]\\*",
    "<br\\s*/?>",
    "https?://[^\\s<>()|]+[^\\s<>()|.,;:!?»\"'*]",
  ].join("|"),
  "gu",
);

function inline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;
  for (const m of text.matchAll(TOKEN)) {
    const tok = m[0];
    const key = m.index;
    if (key > last) out.push(text.slice(last, key));
    last = key + tok.length;
    if (tok.startsWith("`")) {
      out.push(<code key={key}>{tok.replace(/^`+|`+$/g, "")}</code>);
    } else if (tok.startsWith("[")) {
      const link = /^\[([^\]\n]+)\]\(([^\s)]+)\)$/.exec(tok);
      const href = link ? safeHttpUrl(link[2]!) : null;
      out.push(
        link && href ? (
          <Link key={key} href={href}>
            {link[1]}
          </Link>
        ) : (
          tok
        ),
      );
    } else if (tok.startsWith("http")) {
      const href = safeHttpUrl(tok);
      out.push(
        href ? (
          <Link key={key} href={href}>
            {tok.replace(/^https?:\/\/(www\.)?/, "")}
          </Link>
        ) : (
          tok
        ),
      );
    } else if (tok.startsWith("<")) {
      out.push(<br key={key} />);
    } else if (tok.startsWith("**") || tok.startsWith("__")) {
      out.push(<strong key={key}>{inline(tok.slice(2, -2))}</strong>);
    } else if (tok.startsWith("~~")) {
      out.push(<del key={key}>{inline(tok.slice(2, -2))}</del>);
    } else {
      out.push(<em key={key}>{inline(tok.slice(1, -1))}</em>);
    }
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

function Code({ lang, text }: { lang: string; text: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return;
    }
    setCopied(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1500);
  };
  return (
    <div className="md-codebox">
      <div className="md-code-head">
        <span>{lang || "Код"}</span>
        <button type="button" onClick={() => void copy()}>
          <Icon name={copied ? "check" : "copy"} size={12} />
          {copied ? "Скопировано" : "Скопировать"}
        </button>
      </div>
      <pre className="md-code">
        <code>{text}</code>
      </pre>
    </div>
  );
}

/** Words of the lines, one under another, as they were written. */
function Lines({ lines }: { lines: readonly string[] }) {
  return lines.map((l, i) => (
    // biome-ignore lint/suspicious/noArrayIndexKey: lines of one fixed text
    <Fragment key={i}>
      {i > 0 && <br />}
      {inline(l)}
    </Fragment>
  ));
}

function Item({ item }: { item: ListItem }) {
  const [first, ...rest] = item.blocks;
  // A short item has its words right in it, a long one keeps its paragraphs.
  const plain = first?.kind === "para" ? first : null;
  // Its first line in bold is a word in bold there, not a heading.
  const bold = first?.kind === "heading" && first.level === 3 ? first : null;
  const more = plain || bold ? rest : item.blocks;
  const words = (
    <>
      {plain && <Lines lines={plain.lines} />}
      {bold && <strong>{inline(bold.text)}</strong>}
      {more.length > 0 && <Blocks blocks={more} />}
    </>
  );
  if (item.done === null) return <li>{words}</li>;
  return (
    <li className={`md-task${item.done ? " is-done" : ""}`}>
      <span className="md-check" role="img" aria-label={item.done ? "Сделано" : "Не сделано"}>
        {item.done && <Icon name="check" size={10} />}
      </span>
      <div>{words}</div>
    </li>
  );
}

function BlockView({ block }: { block: Block }) {
  switch (block.kind) {
    case "heading": {
      const Tag = `h${block.level}` as const;
      return <Tag className={`md-h${block.level}`}>{inline(block.text)}</Tag>;
    }
    case "para":
      return (
        <p>
          <Lines lines={block.lines} />
        </p>
      );
    case "list": {
      // biome-ignore lint/suspicious/noArrayIndexKey: items of one fixed text
      const items = block.items.map((it, i) => <Item key={i} item={it} />);
      if (!block.ordered) return <ul>{items}</ul>;
      return <ol start={block.start === 1 ? undefined : block.start}>{items}</ol>;
    }
    case "table": {
      const cls = (c: number) => (block.align[c] && block.align[c] !== "left" ? `is-${block.align[c]}` : undefined);
      return (
        <div className="md-table">
          <table>
            <thead>
              <tr>
                {block.head.map((cell, c) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: columns of one fixed table
                  <th key={c} className={cls(c)}>
                    {inline(cell)}
                  </th>
                ))}
              </tr>
            </thead>
            {block.rows.length > 0 && (
              <tbody>
                {block.rows.map((row, r) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: rows of one fixed table
                  <tr key={r}>
                    {row.map((cell, c) => (
                      // biome-ignore lint/suspicious/noArrayIndexKey: columns of one fixed table
                      <td key={c} className={cls(c)}>
                        {inline(cell)}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            )}
          </table>
        </div>
      );
    }
    case "quote":
      return (
        <blockquote>
          <Blocks blocks={block.blocks} />
        </blockquote>
      );
    case "code":
      return <Code lang={block.lang} text={block.text} />;
    case "rule":
      return <hr />;
  }
}

function Blocks({ blocks }: { blocks: readonly Block[] }) {
  // biome-ignore lint/suspicious/noArrayIndexKey: a reply only grows at its end
  return blocks.map((b, i) => <BlockView key={i} block={b} />);
}

export const Markdown = memo(function Markdown({ text }: { text: string }) {
  return (
    <div className="md">
      <Blocks blocks={parseBlocks(text)} />
    </div>
  );
});
