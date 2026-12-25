// Brain games for «Перезагрузка»: sudoku (4×4 and 6×6 with JARVIS's clay
// icons instead of digits), the Schulte table and memory pairs.
// Every puzzle is generated here and has one solution.

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { AccessibleBoardGrid } from "../ui/AccessibleBoardGrid";
import { useLiveAnnouncer } from "../ui/LiveAnnouncer";
import { ART } from "./art";
import { clampResetMinutes } from "./Games";

interface IconItem {
  src: string;
  name: string;
}

const ICON_ITEMS: IconItem[] = [
  { src: ART.step, name: "Шаг" },
  { src: ART.streak, name: "Огонёк" },
  { src: ART.trophy, name: "Кубок" },
  { src: ART.level, name: "Уровень" },
  { src: ART.feed, name: "Лента" },
  { src: ART.words, name: "Слова" },
  { src: ART.games, name: "Игры" },
  { src: ART.breath, name: "Дыхание" },
  { src: ART.sprint, name: "Спринт" },
  { src: ART.workout, name: "Разминка" },
];
const ICONS = ICON_ITEMS.map((item) => item.src);

function shuffle<T>(a: T[]): T[] {
  const b = [...a];
  for (let i = b.length - 1; i > 0; i--) {
    const j = Math.floor(Math.random() * (i + 1));
    [b[i], b[j]] = [b[j]!, b[i]!];
  }
  return b;
}

function useClock(running: boolean) {
  const [sec, setSec] = useState(0);
  useEffect(() => {
    if (!running) return;
    const id = window.setInterval(() => setSec((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [running]);
  return [sec, () => setSec(0)] as const;
}

const clock = (s: number) => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;

/* ---------------- sudoku ---------------- */

export interface SudokuMode {
  id: string;
  n: 4 | 6;
  /** box rows × box cols */
  box: [number, number];
  clues: number;
  icons: boolean;
  label: string;
  meta: string;
  base: number;
}

export const SUDOKU_MODES: SudokuMode[] = [
  { id: "mini", n: 4, box: [2, 2], clues: 6, icons: true, label: "Мини 4×4", meta: "картинки · 1 минута", base: 40 },
  { id: "six", n: 6, box: [2, 3], clues: 14, icons: true, label: "6×6", meta: "картинки · 3 минуты", base: 90 },
];

/** Cells sharing a row, column or box with `i`. */
function peersOf(n: number, box: [number, number]) {
  const all: number[][] = [];
  for (let i = 0; i < n * n; i++) {
    const r = Math.floor(i / n),
      c = i % n;
    const br = Math.floor(r / box[0]) * box[0],
      bc = Math.floor(c / box[1]) * box[1];
    const set = new Set<number>();
    for (let k = 0; k < n; k++) {
      set.add(r * n + k);
      set.add(k * n + c);
    }
    for (let y = br; y < br + box[0]; y++) for (let x = bc; x < bc + box[1]; x++) set.add(y * n + x);
    set.delete(i);
    all.push([...set]);
  }
  return all;
}

/** Count solutions of `g` (0 = empty), stopping at `limit`. */
function solve(g: number[], n: number, peers: number[][], limit: number, randomize: boolean): number {
  let best = -1,
    bestCount = n + 1;
  for (let i = 0; i < g.length; i++) {
    if (g[i]) continue;
    let count = 0;
    for (let v = 1; v <= n; v++) if (!peers[i]!.some((p) => g[p] === v)) count++;
    if (count < bestCount) {
      best = i;
      bestCount = count;
      if (count <= 1) break;
    }
  }
  if (best < 0) return 1;
  let found = 0;
  const values = Array.from({ length: n }, (_, k) => k + 1);
  for (const v of randomize ? shuffle(values) : values) {
    if (peers[best]!.some((p) => g[p] === v)) continue;
    g[best] = v;
    found += solve(g, n, peers, limit - found, randomize);
    if (found >= limit) {
      if (!randomize) g[best] = 0;
      return found;
    }
    g[best] = 0;
  }
  return found;
}

export function makeSudoku(mode: SudokuMode): { puzzle: number[]; solution: number[] } {
  const { n, box } = mode;
  const peers = peersOf(n, box);
  const solution = new Array<number>(n * n).fill(0);
  solve(solution, n, peers, 1, true);
  const puzzle = [...solution];
  let filled = n * n;
  for (const i of shuffle(Array.from({ length: n * n }, (_, k) => k))) {
    if (filled <= mode.clues) break;
    const keep = puzzle[i]!;
    puzzle[i] = 0;
    if (solve([...puzzle], n, peers, 2, false) !== 1) puzzle[i] = keep;
    else filled--;
  }
  return { puzzle, solution };
}

export function Sudoku({ onDone }: { onDone: (score: number, note: string, minutes: number) => void }) {
  const [mode, setMode] = useState<SudokuMode | null>(null);
  if (!mode) {
    return (
      <div className="pz-modes">
        <h3 className="pz-title">Судоку</h3>
        <p className="rs-hint">Каждая строка, столбец и блок без повторов. Вместо цифр — мои 3D-иконки.</p>
        <div className="pz-mode-grid">
          {SUDOKU_MODES.map((m) => (
            <button key={m.id} type="button" className="pz-mode is-icons" onClick={() => setMode(m)}>
              <span className="pz-mode-icons">
                {ICONS.slice(0, m.n === 4 ? 4 : 3).map((src, k) => (
                  <img key={k} src={src} alt="" draggable={false} />
                ))}
              </span>
              <b>{m.label}</b>
              <span>{m.meta}</span>
            </button>
          ))}
        </div>
      </div>
    );
  }
  return <SudokuBoard key={mode.id} mode={mode} onDone={onDone} onBack={() => setMode(null)} />;
}

function SudokuBoard({
  mode,
  onDone,
  onBack,
}: {
  mode: SudokuMode;
  onDone: (score: number, note: string, minutes: number) => void;
  onBack: () => void;
}) {
  const { n, box } = mode;
  const game = useMemo(() => makeSudoku(mode), [mode]);
  const peers = useMemo(() => peersOf(n, box), [n, box]);
  const icons = useMemo(() => (mode.icons ? shuffle(ICON_ITEMS).slice(0, n) : []), [mode.icons, n]);
  const [grid, setGrid] = useState<number[]>(game.puzzle);
  const [notes, setNotes] = useState<number[][]>(() => game.puzzle.map(() => []));
  const [sel, setSel] = useState<number>(() => game.puzzle.findIndex((v) => v === 0));
  const [pencil, setPencil] = useState(false);
  const [mistakes, setMistakes] = useState(0);
  const [hints, setHints] = useState(0);
  const [wrong, setWrong] = useState<number | null>(null);
  const [won, setWon] = useState(false);
  const [sec] = useClock(!won);
  const done = useRef(false);
  const { announce } = useLiveAnnouncer();

  useEffect(() => {
    if (mistakes > 0) {
      announce(`Ошибка. Всего ошибок: ${mistakes}`, "assertive");
    }
  }, [mistakes, announce]);

  useEffect(() => {
    if (won) {
      announce(`Решено! ${clock(sec)}`, "polite");
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [won, announce]);

  const finish = useCallback(() => {
    if (done.current) return;
    done.current = true;
    setWon(true);
    const score = Math.max(10, mode.base - Math.floor(sec / 6) - mistakes * 12 - hints * 18);
    const minutes = clampResetMinutes(sec);
    window.setTimeout(
      () =>
        onDone(
          score,
          `${mode.label} за ${clock(sec)}${mistakes ? `, ошибок ${mistakes}` : ""}${hints ? `, подсказок ${hints}` : ""}`,
          minutes,
        ),
      1300,
    );
  }, [mode, sec, mistakes, hints, onDone]);

  const put = useCallback(
    (v: number) => {
      if (won || sel < 0 || game.puzzle[sel] !== 0) return;
      if (pencil && v > 0) {
        setNotes((ns) =>
          ns.map((x, k) => (k === sel ? (x.includes(v) ? x.filter((y) => y !== v) : [...x, v].sort()) : x)),
        );
        return;
      }
      if (v !== 0 && v !== game.solution[sel]) {
        setMistakes((m) => m + 1);
        setWrong(sel);
        window.setTimeout(() => setWrong(null), 600);
        return;
      }
      const next = grid.map((x, k) => (k === sel ? v : x));
      setGrid(next);
      if (v)
        setNotes((ns) => ns.map((x, k) => (k === sel ? [] : peers[sel]!.includes(k) ? x.filter((y) => y !== v) : x)));
      if (next.every((x, k) => x === game.solution[k])) finish();
      else if (v) {
        // Jump to the next empty cell: no mouse trips between moves.
        const after = next.findIndex((x, k) => k > sel && x === 0);
        setSel(after >= 0 ? after : next.findIndex((x) => x === 0));
      }
    },
    [won, sel, game, pencil, grid, peers, finish],
  );

  const hint = () => {
    const target = sel >= 0 && grid[sel] === 0 ? sel : grid.findIndex((x) => x === 0);
    if (target < 0) return;
    setHints((h) => h + 1);
    setSel(target);
    const next = grid.map((x, k) => (k === target ? game.solution[k]! : x));
    setGrid(next);
    if (next.every((x, k) => x === game.solution[k])) finish();
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key >= "1" && e.key <= String(n)) put(Number(e.key));
      else if (e.key === "Backspace" || e.key === "Delete" || e.key === "0") put(0);
      else if (e.key.toLowerCase() === "n" || e.key.toLowerCase() === "т") setPencil((p) => !p);
      else if (e.key.startsWith("Arrow")) {
        const target = e.target as HTMLElement | null;
        if (target?.closest('[role="grid"]')) return;
        e.preventDefault();
        const d = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -n, ArrowDown: n }[e.key] ?? 0;
        setSel((s) => Math.min(n * n - 1, Math.max(0, (s < 0 ? 0 : s) + d)));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [n, put]);

  const selVal = sel >= 0 ? grid[sel] : 0;
  const valName = (v: number) => (mode.icons ? (icons[v - 1]?.name ?? String(v)) : String(v));
  const face = (v: number) =>
    mode.icons ? <img src={icons[v - 1]!.src} alt="" aria-hidden="true" draggable={false} /> : v;
  const counts = Array.from({ length: n }, (_, k) => grid.filter((x) => x === k + 1).length);

  return (
    <div className={`pz-sudoku is-n${n}${won ? " is-won" : ""}`}>
      <div className="pz-bar">
        <button type="button" className="pz-back" onClick={onBack}>
          ← Режимы
        </button>
        <span className="pz-stat">{mode.label}</span>
        <span className="pz-stat">⏱ {clock(sec)}</span>
        <span className={`pz-stat${mistakes ? " is-bad" : ""}`}>Ошибки {mistakes}</span>
      </div>
      <AccessibleBoardGrid
        rows={n}
        cols={n}
        ariaLabel={`Поле судоку ${mode.label}`}
        className="pz-grid"
        rowClassName="pz-grid-row"
        style={{ ["--n" as string]: n }}
        activeIndex={sel >= 0 ? sel : 0}
        onActiveIndexChange={setSel}
        renderCell={(cell) => {
          const i = cell.index;
          const r = cell.row;
          const c = cell.col;
          const v = grid[i]!;
          const isGiven = game.puzzle[i] !== 0;
          const cellNotes = notes[i]!;
          const cls = [
            "pz-cell",
            isGiven ? "is-given" : "",
            i === sel ? "is-sel" : "",
            sel >= 0 && peers[sel]!.includes(i) ? "is-peer" : "",
            v && v === selVal ? "is-same" : "",
            wrong === i ? "is-wrong" : "",
            (c + 1) % box[1] === 0 && c < n - 1 ? "edge-r" : "",
            (r + 1) % box[0] === 0 && r < n - 1 ? "edge-b" : "",
          ]
            .filter(Boolean)
            .join(" ");
          const labelParts = [
            `Строка ${r + 1}, столбец ${c + 1}: ${v ? valName(v) : "пусто"}`,
            isGiven ? "задано" : "",
            !v && cellNotes.length > 0 ? `заметки: ${cellNotes.map(valName).join(", ")}` : "",
            wrong === i ? "ошибка" : "",
          ].filter(Boolean);
          return (
            <button
              key={i}
              ref={cell.ref}
              type="button"
              role={cell.role}
              tabIndex={cell.tabIndex}
              aria-selected={i === sel}
              aria-label={labelParts.join(", ")}
              className={cls}
              style={{ ["--d" as string]: `${(r + c) * 30}ms` }}
              onClick={() => setSel(i)}
              onFocus={() => {
                cell.onFocus();
                setSel(i);
              }}
              onKeyDown={cell.onKeyDown}
            >
              {v ? (
                face(v)
              ) : cellNotes.length ? (
                <span className="pz-notes" style={{ ["--b" as string]: box[1] }} aria-hidden="true">
                  {Array.from({ length: n }, (_, k) => (
                    <i key={k}>
                      {cellNotes.includes(k + 1) ? mode.icons ? <img src={icons[k]!.src} alt="" /> : k + 1 : ""}
                    </i>
                  ))}
                </span>
              ) : null}
            </button>
          );
        }}
      />
      <div className="pz-pad">
        {Array.from({ length: n }, (_, k) => (
          <button
            key={k}
            type="button"
            className={`pz-key${counts[k]! >= n ? " is-full" : ""}`}
            aria-label={`Поставить ${valName(k + 1)}`}
            onClick={() => put(k + 1)}
            disabled={won}
          >
            {face(k + 1)}
            {!mode.icons && <small>{n - counts[k]!}</small>}
          </button>
        ))}
      </div>
      <div className="pz-tools">
        <button
          type="button"
          className={`pz-tool${pencil ? " is-on" : ""}`}
          aria-pressed={pencil}
          onClick={() => setPencil((p) => !p)}
        >
          ✎ Заметки {pencil ? "вкл" : "выкл"}
        </button>
        <button type="button" className="pz-tool" onClick={() => put(0)}>
          ⌫ Стереть
        </button>
        <button type="button" className="pz-tool is-hint" onClick={hint} disabled={won}>
          ✦ Подсказка Джарвиса
        </button>
      </div>
      {won && <div className="pz-win">Решено! {clock(sec)}</div>}
    </div>
  );
}

/* ---------------- Schulte table ---------------- */

export function Schulte({ onDone }: { onDone: (score: number, note: string, minutes: number) => void }) {
  const [cells, setCells] = useState(() => shuffle(Array.from({ length: 25 }, (_, k) => k + 1)));
  const [next, setNext] = useState(1);
  const [bad, setBad] = useState<number | null>(null);
  const [started, setStarted] = useState(false);
  const [sec, resetClock] = useClock(started && next <= 25);
  const t0 = useRef(0);
  const { announce } = useLiveAnnouncer();

  useEffect(() => {
    if (bad !== null) {
      announce(`Неверно, ищите число ${next}`, "assertive");
    }
  }, [bad, next, announce]);
  const restart = () => {
    setCells(shuffle(cells));
    setNext(1);
    setStarted(false);
    resetClock();
  };
  const tap = (v: number) => {
    if (next > 25) return;
    if (!started) {
      setStarted(true);
      t0.current = performance.now();
    }
    if (v !== next) {
      setBad(v);
      window.setTimeout(() => setBad(null), 300);
      return;
    }
    if (v === 25) {
      const s = (performance.now() - t0.current) / 1000;
      setNext(26);
      onDone(Math.max(5, Math.round(180 - s * 3)), `25 чисел за ${s.toFixed(1)} с`, clampResetMinutes(s));
    } else setNext(v + 1);
  };
  return (
    <div className="pz-schulte">
      <div className="pz-bar">
        <span className="pz-stat">
          Найди: <b className="pz-next">{next <= 25 ? next : "✓"}</b>
        </span>
        <span className="pz-stat">⏱ {sec} с</span>
        <button type="button" className="pz-back" onClick={restart} disabled={next > 25}>
          ↻ Заново
        </button>
      </div>
      <AccessibleBoardGrid
        rows={5}
        cols={5}
        ariaLabel="Таблица Шульте 5 на 5"
        className="pz-schulte-grid"
        rowClassName="pz-schulte-row"
        renderCell={(cell) => {
          const v = cells[cell.index]!;
          const done = v < next;
          return (
            <button
              key={v}
              ref={cell.ref}
              type="button"
              role={cell.role}
              tabIndex={cell.tabIndex}
              aria-label={`Строка ${cell.row + 1}, столбец ${cell.col + 1}, число ${v}${done ? ", найдено" : ""}`}
              className={`pz-sc${done ? " is-done" : ""}${bad === v ? " is-bad" : ""}`}
              onClick={() => tap(v)}
              onFocus={cell.onFocus}
              onKeyDown={cell.onKeyDown}
            >
              {v}
            </button>
          );
        }}
      />
      <p className="rs-hint">
        Смотри в центр и находи числа по порядку от 1 до 25. Тренирует внимание и периферийное зрение.
      </p>
    </div>
  );
}

/* ---------------- memory pairs ---------------- */

export function Memory({ onDone }: { onDone: (score: number, note: string, minutes: number) => void }) {
  const deck = useMemo(
    () =>
      shuffle(
        shuffle(ICON_ITEMS)
          .slice(0, 8)
          .flatMap((item, k) => [
            { k, ...item },
            { k, ...item },
          ]),
      ),
    [],
  );
  const [open, setOpen] = useState<number[]>([]);
  const [matched, setMatched] = useState<Set<number>>(new Set());
  const [moves, setMoves] = useState(0);
  const [sec] = useClock(matched.size < 8 && moves > 0);
  const { announce } = useLiveAnnouncer();

  useEffect(() => {
    if (matched.size > 0) {
      announce(matched.size === 8 ? "Все пары найдены!" : `Пара найдена. ${matched.size} из 8`, "polite");
    }
  }, [matched.size, announce]);
  const flip = (i: number) => {
    if (open.length === 2 || open.includes(i) || matched.has(deck[i]!.k)) return;
    const now = [...open, i];
    setOpen(now);
    if (now.length === 2) {
      setMoves((m) => m + 1);
      const [a, b] = now as [number, number];
      if (deck[a]!.k === deck[b]!.k) {
        const m = new Set(matched).add(deck[a]!.k);
        setMatched(m);
        setOpen([]);
        if (m.size === 8) {
          const minutes = clampResetMinutes(sec);
          window.setTimeout(
            () =>
              onDone(
                Math.max(10, 120 - (moves + 1 - 8) * 6 - Math.floor(sec / 3)),
                `${moves + 1} ходов, ${sec} с`,
                minutes,
              ),
            900,
          );
        }
      } else window.setTimeout(() => setOpen([]), 750);
    }
  };
  return (
    <div className="pz-memory">
      <div className="pz-bar">
        <span className="pz-stat">Пары {matched.size} из 8</span>
        <span className="pz-stat">Ходы {moves}</span>
        <span className="pz-stat">⏱ {sec} с</span>
      </div>
      <AccessibleBoardGrid
        rows={4}
        cols={4}
        ariaLabel="Игровое поле «Память» 4 на 4"
        className="pz-mem-grid"
        rowClassName="pz-mem-row"
        renderCell={(cell) => {
          const i = cell.index;
          const c = deck[i]!;
          const isMatched = matched.has(c.k);
          const up = open.includes(i) || isMatched;
          const stateLabel = isMatched
            ? `открыта, пара найдена, ${c.name}`
            : up
              ? `открыта, ${c.name}`
              : "закрытая карта";
          return (
            <button
              key={i}
              ref={cell.ref}
              type="button"
              role={cell.role}
              tabIndex={cell.tabIndex}
              aria-pressed={up}
              aria-label={`Строка ${cell.row + 1}, столбец ${cell.col + 1}: ${stateLabel}`}
              className={`pz-mem${up ? " is-up" : ""}${isMatched ? " is-matched" : ""}`}
              onClick={() => flip(i)}
              onFocus={cell.onFocus}
              onKeyDown={cell.onKeyDown}
            >
              <span className="pz-mem-inner" aria-hidden="true">
                <span className="pz-mem-back">
                  <i />
                  <i />
                </span>
                <span className="pz-mem-face">
                  <img src={c.src} alt="" draggable={false} />
                </span>
              </span>
            </button>
          );
        }}
      />
      <p className="rs-hint">Открывай по две карты и запоминай, где что лежит. Меньше ходов, больше очков.</p>
    </div>
  );
}
