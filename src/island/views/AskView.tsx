// The chat on the island. One line under the decks; what it needs appears over
// it in place of the deck: actions for «/», targets for «@», the conversation.

import { invoke } from "@tauri-apps/api/core";
import { type KeyboardEvent, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ipc } from "../../lib/ipc";
import type { RoutineItem } from "../../lib/types";
import { hasTauri } from "../../lib/workspace-ipc";
import { describeRecipe, type RecipeSummary, sayToRun } from "../../settings/recipesModel";
import { useAgent } from "../../store/agent";
import { useArea } from "../../store/area";
import { useAsk } from "../../store/ask";
import { useHub } from "../../store/hub";
import { islandInputHandlers, useIsland } from "../../store/island";
import { toggleVoice } from "../../store/voice";
import { Icon, type IconName } from "../../ui/Icon";
import { Markdown } from "../../workspace/Markdown";
import { groupRows, needsThinking, Steps, Words } from "../../workspace/Steps";
import { ToolRow } from "../../workspace/ToolRow";
import { ACTIONS, type Action, type Mention, matchActions, mentionLabel, type Token, tokenAt } from "../ask/tokens";
import "./ask.css";

interface Row {
  key: string;
  icon: IconName;
  name: string;
  hint: string;
  pick: () => void;
}

interface Target {
  kind: Mention["kind"];
  label: string;
  sub: string;
  hwnd?: number;
  path?: string;
}

const TARGET_ICON: Record<Mention["kind"], IconName> = {
  screen: "eye",
  monitor: "laptop",
  window: "window",
  app: "rocket",
  file: "file",
};

/** Visual QA and plain browser: what the computer would offer. */
const SAMPLE_TARGETS: Target[] = [
  { kind: "window", label: "Макет сайта – Figma", sub: "Figma, монитор 1", hwnd: 1 },
  { kind: "window", label: "Входящие – Gmail", sub: "chrome, монитор 2", hwnd: 2 },
  { kind: "monitor", label: "монитор 1", sub: "основной, 2560×1440" },
  { kind: "monitor", label: "монитор 2", sub: "1920×1080" },
];

const plain = (s: string) => s.toLowerCase().replace(/ё/g, "е");

function useTargets(token: Token | null): Target[] {
  const query = token?.kind === "@" ? token.query : null;
  const shelf = useHub((s) => s.shelf);
  const [found, setFound] = useState<Target[]>([]);
  useEffect(() => {
    if (query === null) return;
    if (!hasTauri()) {
      setFound(SAMPLE_TARGETS.filter((t) => plain(t.label).includes(plain(query))));
      return;
    }
    let alive = true;
    const t = window.setTimeout(() => {
      void invoke<Target[]>("ask_targets", { query })
        .then((list) => alive && setFound(list))
        .catch(() => alive && setFound([]));
    }, 60);
    return () => {
      alive = false;
      window.clearTimeout(t);
    };
  }, [query]);
  return useMemo(() => {
    if (query === null) return [];
    const files = shelf
      .filter((i) => i.kind === "file" && i.exists && plain(i.label).includes(plain(query)))
      .map((i): Target => ({ kind: "file", label: i.label, sub: "На полке", path: i.value }));
    const screen: Target[] = "экран".startsWith(plain(query))
      ? [{ kind: "screen", label: "экран", sub: "Что сейчас видно" }]
      : [];
    return [...screen, ...found, ...files];
  }, [query, shelf, found]);
}

function useRoutines(on: boolean): Array<Action & { routine: string }> {
  const [list, setList] = useState<RoutineItem[]>([]);
  useEffect(() => {
    if (!on || !hasTauri()) return;
    let alive = true;
    void invoke<RoutineItem[]>("hub_routines_list")
      .then((r) => alive && setList(r ?? []))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [on]);
  return useMemo(
    () =>
      list.map((r) => ({
        id: `routine-${r.id}`,
        routine: r.id,
        name: r.title.toLowerCase(),
        hint: r.subtitle || "Сценарий",
        icon: "bolt",
        also: "сценарий",
      })),
    [list],
  );
}

/** Tasks the user has shown once. */
function useRecipes(on: boolean): Action[] {
  const [list, setList] = useState<RecipeSummary[]>([]);
  useEffect(() => {
    if (!on || !hasTauri()) return;
    let alive = true;
    void invoke<RecipeSummary[]>("recipes_list")
      .then((r) => alive && setList(r ?? []))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [on]);
  return useMemo(
    () =>
      list.map((r) => ({
        id: `recipe-${r.id}`,
        name: r.name.toLowerCase(),
        hint: describeRecipe(r),
        icon: "bolt",
        also: "дело повтори сделай",
        say: sayToRun(r),
      })),
    [list],
  );
}

/** What is typed after «/» or «@», as rows to pick from. */
function useRows(token: Token | null, done: (text: string, caret?: number) => void): Row[] {
  const targets = useTargets(token);
  const routines = useRoutines(token?.kind === "/");
  const recipes = useRecipes(token?.kind === "/");
  const { send, mention, text } = { ...useAsk.getState(), text: useAsk((s) => s.text) };
  if (!token) return [];
  if (token.kind === "@") {
    return targets.map((t, i) => ({
      key: `${t.kind}${t.hwnd ?? t.label}${i}`,
      icon: TARGET_ICON[t.kind],
      name: t.label,
      hint: t.sub,
      pick: () => {
        const label = mentionLabel(t.label);
        mention({ kind: t.kind, label, hwnd: t.hwnd, path: t.path });
        const head = `${text.slice(0, token.from)}@${label} `;
        done(head + text.slice(token.to).trimStart(), head.length);
      },
    }));
  }
  return matchActions<Action & { routine?: string }>([...ACTIONS, ...recipes, ...routines], token.query).map((a) => ({
    key: a.id,
    icon: a.icon,
    name: a.name,
    hint: a.hint,
    pick: () => {
      if (a.write) return done(a.write, a.write.length);
      done("");
      if (a.say) void send(a.say);
      else if (a.routine) {
        useAsk.setState({ from: useAgent.getState().items.length });
        void invoke("hub_routine_run", { id: a.routine }).catch(console.error);
      } else act(a.id);
    },
  }));
}

function act(id: string) {
  const island = useIsland.getState();
  if (id === "area") void useArea.getState().openPicker();
  else if (id === "voice") void toggleVoice();
  else if (id === "chat") island.set({ workspaceOpen: true });
  else if (id === "settings") void ipc.settings.open();
  else if (id === "new") {
    useAsk.getState().close();
    void useAgent.getState().newConversation();
  }
}

function Palette({ rows, at, onAt, kind }: { rows: Row[]; at: number; onAt: (i: number) => void; kind: "/" | "@" }) {
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    box.current?.children[at]?.scrollIntoView({ block: "nearest" });
  }, [at]);
  if (rows.length === 0) {
    return (
      <p className="ask-none">
        {kind === "/"
          ? "Такого действия нет. Сотрите «/» и скажите своими словами."
          : "Ничего с таким именем не открыто."}
      </p>
    );
  }
  return (
    <div
      ref={box}
      id="ask-list"
      className="ask-list"
      role="listbox"
      aria-label={kind === "/" ? "Действия" : "Куда смотреть"}
    >
      {rows.map((r, i) => (
        <div
          key={r.key}
          id={`ask-${i}`}
          role="option"
          tabIndex={-1}
          aria-selected={i === at}
          className={`ask-row${i === at ? " is-at" : ""}`}
          onPointerMove={() => i !== at && onAt(i)}
          // Keep the keyboard in the line.
          onMouseDown={(e) => e.preventDefault()}
          onClick={r.pick}
        >
          <Icon name={r.icon} size={14} />
          <span className="ask-row-name">{kind === "/" ? `/${r.name}` : r.name}</span>
          <span className="ask-row-hint">{r.hint}</span>
        </div>
      ))}
    </div>
  );
}

function Talk({ from }: { from: number }) {
  const all = useAgent((s) => s.items);
  const busy = useAgent((s) => s.activeTurn !== null);
  const phase = useAgent((s) => s.phase);
  const confirm = useAgent((s) => s.confirm);
  const items = all.slice(Math.min(from, all.length));
  const rows = groupRows(items);
  const box = useRef<HTMLDivElement>(null);
  const inner = useRef<HTMLDivElement>(null);
  const waiting = items.find((it) => it.kind === "tool" && it.status === "awaiting");

  useLayoutEffect(() => {
    const el = inner.current;
    if (!el) return;
    const measure = () => {
      useAsk.setState({ height: el.offsetHeight });
      box.current?.scrollTo({ top: box.current.scrollHeight });
    };
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(el);
    return () => seen.disconnect();
  }, []);

  return (
    <div className={`ask-talk${busy ? " is-busy" : ""}`} ref={box}>
      <div className="ask-talk-inner" ref={inner} role="log" aria-live="polite">
        {rows.map((row, i) => {
          if (row.kind === "tools") {
            const live = busy && i === rows.length - 1;
            return <Steps key={row.id} tools={row.tools} live={live} phase={live ? phase : null} last={3} />;
          }
          const it = row.item;
          if (it.kind === "user")
            return (
              <p key={it.id} className="ask-mine">
                <Words text={it.text} />
              </p>
            );
          if (it.kind === "assistant")
            return it.text.trim() ? (
              <div key={it.id} className="ask-his">
                <Markdown text={it.text} />
              </div>
            ) : null;
          if (it.kind === "notice")
            return (
              <p key={it.id} className="ask-notice">
                {it.text}
              </p>
            );
          return it.status === "awaiting" ? null : <ToolRow key={it.id} item={it} />;
        })}
        {waiting?.kind === "tool" ? (
          <div className="voice-confirm ask-confirm" role="group" aria-label="Нужно подтверждение">
            <span className="voice-confirm-title">{waiting.title}</span>
            <button type="button" className="btn btn-quiet" onClick={() => void confirm(waiting.id, false)}>
              Отклонить
            </button>
            <button type="button" className="btn btn-solid" onClick={() => void confirm(waiting.id, true)}>
              Разрешить
            </button>
          </div>
        ) : busy && needsThinking(rows) ? (
          <Steps tools={[]} live phase={phase} />
        ) : null}
      </div>
    </div>
  );
}

/** Everything the chat puts in place of the deck, and the line itself. The
 *  deck is `children`: typing plain words does not cover it. */
export function AskView({ children }: { children: React.ReactNode }) {
  const text = useAsk((s) => s.text);
  const from = useAsk((s) => s.from);
  const busy = useAgent((s) => s.activeTurn !== null);
  const input = useRef<HTMLInputElement>(null);
  const [caret, setCaret] = useState(0);
  const [focused, setFocused] = useState(false);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const [at, setAt] = useState(0);
  const wanted = useRef<number | null>(null);
  const [placed, setPlaced] = useState(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs once per `put`
  useLayoutEffect(() => {
    if (wanted.current !== null) input.current?.setSelectionRange(wanted.current, wanted.current);
    wanted.current = null;
  }, [placed]);
  const handlers = islandInputHandlers();

  const mentions = useAsk((s) => s.mentions);
  const found = focused
    ? tokenAt(
        text,
        caret,
        mentions.map((m) => m.label),
      )
    : null;
  const token = found && dismissed !== `${found.kind}${found.from}` ? found : null;

  const put = (value: string, to = value.length) => {
    useAsk.getState().setText(value);
    setCaret(to);
    setDismissed(null);
    input.current?.focus();
    // Placed as soon as the text is in the line: fast typing goes on after it.
    wanted.current = to;
    setPlaced((n) => n + 1);
  };
  const rows = useRows(token, (value, to) => {
    if (value) return put(value, to);
    useAsk.getState().setText("");
    setCaret(0);
    input.current?.blur();
  });
  const query = token ? token.kind + token.query : "";
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new query starts from the top
  useEffect(() => setAt(0), [query]);
  const pos = Math.min(at, Math.max(0, rows.length - 1));

  // He has answered and the pointer is still here: go on typing.
  const was = useRef(busy);
  useEffect(() => {
    if (was.current && !busy && from !== null && useIsland.getState().pointerInside) input.current?.focus();
    was.current = busy;
  }, [busy, from]);

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return;
    // The same key in the Russian layout, where nobody starts with a full stop.
    if (e.code === "Slash" && e.key === "." && !text) {
      e.preventDefault();
      put("/");
      return;
    }
    if (token && rows.length > 0) {
      const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
      if (step) {
        e.preventDefault();
        setAt((pos + step + rows.length) % rows.length);
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        rows[pos]!.pick();
        return;
      }
    }
    if (e.key === "Enter") {
      e.preventDefault();
      if (text.trim() && !(token?.kind === "/")) void useAsk.getState().send();
    } else if (e.key === "Escape") {
      if (token) setDismissed(`${token.kind}${token.from}`);
      else if (text) put("");
      else if (from !== null) useAsk.getState().close();
      else {
        input.current?.blur();
        return;
      }
      e.preventDefault();
      e.stopPropagation();
    }
  };

  return (
    <>
      {token && (rows.length > 0 || token.kind === "/" || !token.query.includes(" ")) ? (
        <Palette rows={rows} at={pos} onAt={setAt} kind={token.kind} />
      ) : from !== null ? (
        <Talk from={from} />
      ) : (
        children
      )}
      <div className="ask-line">
        <button
          type="button"
          className={`ask-key is-plus${token?.kind === "/" ? " is-open" : ""}`}
          title="Действия. «@» в строке: окно, монитор, программа или файл"
          aria-label="Действия"
          onMouseDown={(e) => e.preventDefault()}
          onClick={() => put(token?.kind === "/" ? "" : "/")}
        >
          <Icon name="plus" size={16} />
        </button>
        <input
          ref={input}
          className="ask-input"
          value={text}
          onChange={(e) => {
            useAsk.getState().setText(e.target.value);
            setCaret(e.target.selectionStart ?? e.target.value.length);
            if (!e.target.value) setDismissed(null);
          }}
          onSelect={(e) => setCaret(e.currentTarget.selectionStart ?? 0)}
          onKeyDown={onKeyDown}
          onFocus={() => {
            setFocused(true);
            handlers.onFocus();
          }}
          onBlur={() => {
            setFocused(false);
            handlers.onBlur();
          }}
          role="combobox"
          aria-expanded={token !== null}
          aria-controls="ask-list"
          aria-activedescendant={token && rows.length > 0 ? `ask-${pos}` : undefined}
          aria-label="Сообщение Джарвису"
          placeholder={busy ? "Можно дополнить" : "Спросите или скажите, что сделать"}
          spellCheck={false}
          autoComplete="off"
        />
        {from !== null && !text && (
          <button
            type="button"
            className="ask-key"
            title="Свернуть разговор"
            aria-label="Свернуть разговор"
            onClick={() => useAsk.getState().close()}
          >
            <Icon name="collapse" size={13} />
          </button>
        )}
        {busy && !text ? (
          <button
            type="button"
            className="ask-key is-stop"
            title="Остановить"
            aria-label="Остановить"
            onClick={() => void useAgent.getState().cancel()}
          >
            <Icon name="stop" size={12} />
          </button>
        ) : text.trim() ? (
          <button
            type="button"
            className="ask-key is-send"
            title="Отправить"
            aria-label="Отправить"
            onMouseDown={(e) => e.preventDefault()}
            onClick={() => void useAsk.getState().send()}
          >
            <Icon name="send" size={13} />
          </button>
        ) : (
          <button
            type="button"
            className="ask-key is-mic"
            title="Голосовой режим"
            aria-label="Голосовой режим"
            onClick={() => void toggleVoice()}
          >
            <Icon name="mic" size={16} />
          </button>
        )}
      </div>
    </>
  );
}
