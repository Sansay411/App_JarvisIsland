// The face of «Полка»: what the user put aside and his everyday folders as
// folder cards, and under them the newest pictures. A picture, or everything
// put aside, can be dragged out into any window; a click opens it.

import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { isTauri } from "../../lib/ipc";
import type { ShelfItem } from "../../lib/types";
import { FOLDER_NAME, folderCount, folderNote, useDesk } from "../../store/desk";
import { showFiles } from "../../store/files";
import { useHub } from "../../store/hub";
import { Icon, type IconName } from "../../ui/Icon";
import { useShelfThumb } from "../shelfThumbs";
import { useDragOut } from "./dragOut";
import { useRowWheel } from "./rowWheel";
import { sendBatchToChat } from "./shelfChat";
import "./shelf.css";

/** The front of a folder with its tab, 114 by 58. */
const FRONT = "M0 12Q0 0 12 0H38C46 0 47 10 55 10H102Q114 10 114 22V45Q114 58 101 58H13Q0 58 0 45Z";

const cover = (thumb: string | null) => (thumb ? { backgroundImage: `url("${thumb}")` } : undefined);

function Paper({ path, at }: { path: string | null; at: number }) {
  return <i className={`fd-paper p${at}`} style={cover(useShelfThumb(path))} />;
}

function FolderCard({
  name,
  note,
  covers,
  icon,
  hint,
  own = false,
  empty = false,
  drag = [],
  onOpen,
}: {
  name: string;
  note: string;
  covers: string[];
  icon: IconName;
  hint: string;
  /** What was put aside, not a folder of the computer. */
  own?: boolean;
  /** Nothing inside: no papers either. */
  empty?: boolean;
  drag?: string[];
  onOpen: () => void;
}) {
  const out = useDragOut(drag);
  return (
    <button type="button" className={`fd rise${own ? " is-own" : ""}`} title={hint} onClick={onOpen} {...out}>
      <span className="fd-back" />
      {(empty ? [] : [2, 1, 0]).map((i) => (
        <Paper key={i} at={i} path={covers[i] ?? null} />
      ))}
      <svg className="fd-front" viewBox="0 0 114 58" preserveAspectRatio="none" aria-hidden="true">
        <path d={FRONT} fill={own ? "url(#fd-own)" : "url(#fd-any)"} />
      </svg>
      <span className="fd-text">
        <strong>{name}</strong>
        <span>{note}</span>
      </span>
      <span className="fd-go" aria-hidden="true">
        <Icon name={icon} size={12} />
      </span>
    </button>
  );
}

function Picture({ path, name, mine = false }: { path: string; name: string; mine?: boolean }) {
  const thumb = useShelfThumb(path);
  const drag = useDragOut([path]);
  const keep = useHub((s) => s.shelfAddFiles);
  return (
    <div className={`rc${mine ? " is-mine" : ""}`}>
      <button
        type="button"
        className="rc-pic"
        title={name}
        aria-label={name}
        style={cover(thumb)}
        onClick={() => void showFiles([path])}
        {...drag}
      >
        {!thumb && <Icon name="file" size={16} />}
      </button>
      {!mine && (
        <button
          type="button"
          className="rc-keep"
          title="Отложить на полку"
          aria-label={`Отложить ${name}`}
          onClick={() => void keep([path])}
        >
          <Icon name="plus" size={11} />
        </button>
      )}
    </div>
  );
}

/** Puts on the shelf what was copied, and says on itself how it went. */
function PasteButton() {
  const paste = useHub((s) => s.shelfPaste);
  const [said, setSaid] = useState<"done" | "nothing" | null>(null);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const press = async () => {
    setSaid((await paste()) ? "done" : "nothing");
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setSaid(null), 1800);
  };
  return (
    <button type="button" className="sh-btn" title="Отложить то, что скопировано" onClick={() => void press()}>
      <Icon name={said === "done" ? "check" : "clipboard"} size={13} />
      {said === "done" ? "Отложено" : said === "nothing" ? "Буфер пуст" : "Вставить"}
    </button>
  );
}

const isFile = (i: ShelfItem) => i.kind === "file" && i.exists;

export function FolderDeck({ onShelf }: { onShelf: () => void }) {
  const shelf = useHub((s) => s.shelf);
  const folders = useDesk((s) => s.folders);
  const recent = useDesk((s) => s.recent);
  const load = useDesk((s) => s.load);
  const row = useRowWheel();
  useEffect(() => {
    void load();
  }, [load]);

  const now = new Date();
  const mine = shelf.filter(isFile);
  const kept = new Set(mine.map((i) => i.value));
  const ready = shelf.filter((i) => i.kind !== "file" || i.exists);
  return (
    <div className="fd-deck">
      <svg width="0" height="0" aria-hidden="true" style={{ position: "absolute" }}>
        <linearGradient id="fd-any" x2="0" y2="1">
          <stop stopColor="#3f414b" stopOpacity="0.96" />
          <stop offset="1" stopColor="#24252b" />
        </linearGradient>
        <linearGradient id="fd-own" x2="0" y2="1">
          <stop stopColor="#8fd8ff" stopOpacity="0.96" />
          <stop offset="1" stopColor="#2f7eec" />
        </linearGradient>
      </svg>
      <div className="fd-row">
        <FolderCard
          own
          empty={shelf.length === 0}
          name="Отложено"
          note={shelf.length > 0 ? `${shelf.length} шт` : "пусто"}
          hint={
            mine.length > 0
              ? "Открыть отложенное. Потяните, чтобы вынести все файлы"
              : "Перетащите сюда файл или откройте, чтобы добавить текст или ссылку"
          }
          covers={mine.slice(0, 3).map((i) => i.value)}
          drag={mine.map((i) => i.value)}
          icon="chevron"
          onOpen={onShelf}
        />
        {folders.map((f) => (
          <FolderCard
            key={f.id}
            name={FOLDER_NAME[f.id]}
            empty={f.count === 0}
            note={folderCount(f)}
            hint={`Открыть «${FOLDER_NAME[f.id]}» в проводнике: ${folderNote(f, now)}`}
            covers={f.covers}
            icon="external"
            onOpen={() => {
              if (isTauri()) void invoke("files_action", { paths: [f.path], action: "open" });
            }}
          />
        ))}
      </div>
      <div className="sh-bar rise">
        <span>Недавние</span>
        <PasteButton />
        <button
          type="button"
          className="sh-btn"
          title="Передать всё отложенное в чат"
          disabled={ready.length === 0}
          onClick={() => sendBatchToChat(ready)}
        >
          <Icon name="chat" size={13} />
          Отложенное в чат
        </button>
      </div>
      <div className="rc-row rise" {...row}>
        {mine.map((i) => (
          <Picture key={i.id} path={i.value} name={i.label} mine />
        ))}
        {recent
          .filter((r) => !kept.has(r.path))
          .map((r) => (
            <Picture key={r.path} path={r.path} name={r.name} />
          ))}
        {mine.length + recent.length === 0 && <p className="rc-none">Здесь появятся свежие картинки и снимки экрана</p>}
      </div>
    </div>
  );
}
