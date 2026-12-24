// Embedded board games inside «Перезагрузка» (Chess, Russian Checkers,
// Battleship). Light theme, all difficulty modes, zero voice/chat/LLM tokens.

import { useEffect, useRef, useState } from "react";
import { useLiveAnnouncer } from "../ui/LiveAnnouncer";
import {
  applyChessMove,
  chooseChessMove,
  createChessState,
  hintChessMove,
  type ChessMove,
  type ChessState,
} from "../games/chess";
import {
  applyCheckersMove,
  chooseCheckersMove,
  createCheckersState,
  hintCheckersMove,
  type CheckersMove,
  type CheckersState,
} from "../games/checkers";
import {
  chooseBattleshipShot,
  createBattleshipState,
  fireJarvisShot,
  firePlayerShot,
  hintBattleshipShot,
  randomFleet,
  startBattleshipMatch,
  type BattleshipState,
  type Ship,
} from "../games/battleship";
import { ChessBoard } from "../games/ChessBoard";
import { CheckersBoard } from "../games/CheckersBoard";
import { BattleshipBoard } from "../games/BattleshipBoard";
import { isSfxMuted, setSfxMuted, sfx } from "../games/sfx";
import { DIFFICULTY_LABELS, GAME_META, type AllGameStats, type BoardGameId, type Difficulty } from "../games/types";
import { Icon } from "../ui/Icon";

const STATS_KEY = "jarvis.reset.boardStats";
const SFX_KEY = "jarvis.reset.boardSfxMuted";

function emptyStats(): AllGameStats {
  return {
    chess: { wins: 0, losses: 0, draws: 0, streak: 0 },
    checkers: { wins: 0, losses: 0, draws: 0, streak: 0 },
    battleship: { wins: 0, losses: 0, draws: 0, streak: 0 },
  };
}

function loadStats(): AllGameStats {
  try {
    const raw = localStorage.getItem(STATS_KEY);
    if (!raw) return emptyStats();
    const parsed = JSON.parse(raw) as Partial<AllGameStats>;
    return {
      chess: { ...emptyStats().chess, ...(parsed.chess ?? {}) },
      checkers: { ...emptyStats().checkers, ...(parsed.checkers ?? {}) },
      battleship: { ...emptyStats().battleship, ...(parsed.battleship ?? {}) },
    };
  } catch {
    return emptyStats();
  }
}

function saveStats(stats: AllGameStats) {
  try {
    localStorage.setItem(STATS_KEY, JSON.stringify(stats));
  } catch {
    /* ignore storage limits */
  }
}

function recordResult(
  prev: AllGameStats,
  game: BoardGameId,
  outcome: "win" | "loss" | "draw",
): AllGameStats {
  const cur = prev[game];
  const nextEntry =
    outcome === "win"
      ? { wins: cur.wins + 1, losses: cur.losses, draws: cur.draws, streak: cur.streak >= 0 ? cur.streak + 1 : 1 }
      : outcome === "loss"
        ? { wins: cur.wins, losses: cur.losses + 1, draws: cur.draws, streak: cur.streak <= 0 ? cur.streak - 1 : -1 }
        : { wins: cur.wins, losses: cur.losses, draws: cur.draws + 1, streak: 0 };
  const next = { ...prev, [game]: nextEntry };
  saveStats(next);
  return next;
}

interface BoardGameViewProps {
  game: BoardGameId;
  onDone: (score: number, note: string) => void;
}

export function BoardGameView({ game, onDone }: BoardGameViewProps) {
  const [difficulty, setDifficulty] = useState<Difficulty>("medium");
  const [stats, setStats] = useState<AllGameStats>(() => loadStats());
  const [muted, setMuted] = useState<boolean>(() => {
    try {
      const m = localStorage.getItem(SFX_KEY) === "1";
      setSfxMuted(m);
      return m;
    } catch {
      return isSfxMuted();
    }
  });
  const [flipped, setFlipped] = useState(false);
  const [thinking, setThinking] = useState(false);
  const [hintText, setHintText] = useState<string | null>(null);

  // Chess state
  const [chess, setChess] = useState<ChessState>(() => createChessState());
  const [chessUndo, setChessUndo] = useState<ChessState[]>([]);
  const [chessHint, setChessHint] = useState<ChessMove | null>(null);

  // Checkers state
  const [checkers, setCheckers] = useState<CheckersState>(() => createCheckersState());
  const [checkersUndo, setCheckersUndo] = useState<CheckersState[]>([]);
  const [checkersHint, setCheckersHint] = useState<CheckersMove | null>(null);

  // Battleship state
  const [battleship, setBattleship] = useState<BattleshipState>(() => createBattleshipState());
  const [bsHintCell, setBsHintCell] = useState<number | null>(null);

  const timerRef = useRef<number | null>(null);
  const matchTokenRef = useRef(0);
  const recordedTokenRef = useRef(-1);

  const clearTimers = () => {
    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  };

  useEffect(() => () => clearTimers(), []);

  useEffect(() => {
    clearTimers();
    matchTokenRef.current += 1;
    recordedTokenRef.current = -1;
    setThinking(false);
    setHintText(null);
    setChessHint(null);
    setCheckersHint(null);
    setBsHintCell(null);
  }, [game]);

  const toggleSfx = () => {
    const next = !muted;
    setMuted(next);
    setSfxMuted(next);
    try {
      localStorage.setItem(SFX_KEY, next ? "1" : "0");
    } catch {
      /* ignore */
    }
  };

  const finishRecorded = (outcome: "win" | "loss" | "draw") => {
    if (recordedTokenRef.current === matchTokenRef.current) return;
    recordedTokenRef.current = matchTokenRef.current;
    setStats((prev) => recordResult(prev, game, outcome));
    if (outcome === "win") sfx.win();
    else if (outcome === "loss") sfx.lose();
  };

  const newMatch = () => {
    clearTimers();
    matchTokenRef.current += 1;
    recordedTokenRef.current = -1;
    setThinking(false);
    setHintText(null);
    setChessHint(null);
    setCheckersHint(null);
    setBsHintCell(null);
    if (game === "chess") {
      setChess(createChessState());
      setChessUndo([]);
    } else if (game === "checkers") {
      setCheckers(createCheckersState());
      setCheckersUndo([]);
    } else {
      setBattleship(createBattleshipState());
    }
  };

  const handleChessMove = (m: ChessMove) => {
    if (thinking || chess.status !== "playing" || chess.turn !== "w") return;
    const token = matchTokenRef.current;
    setChessUndo((u) => [...u.slice(-23), chess]);
    setChessHint(null);
    setHintText(null);

    const afterPlayer = applyChessMove(chess, m);
    setChess(afterPlayer);
    const pLast = afterPlayer.history.at(-1);
    if (pLast?.checkmate) sfx.win();
    else if (pLast?.check) sfx.check();
    else if (m.promotion) sfx.promote();
    else if (pLast?.captured) sfx.capture();
    else sfx.move();

    if (afterPlayer.status !== "playing") {
      finishRecorded(afterPlayer.winner === "w" ? "win" : afterPlayer.winner === "b" ? "loss" : "draw");
      return;
    }

    setThinking(true);
    timerRef.current = window.setTimeout(() => {
      if (matchTokenRef.current !== token) return;
      const jm = chooseChessMove(afterPlayer, difficulty);
      if (!jm) {
        setThinking(false);
        return;
      }
      const afterJarvis = applyChessMove(afterPlayer, jm);
      setChess(afterJarvis);
      setThinking(false);
      const jLast = afterJarvis.history.at(-1);
      if (jLast?.check) sfx.check();
      else if (jm.promotion) sfx.promote();
      else if (jLast?.captured) sfx.capture();
      else sfx.move();

      if (afterJarvis.status !== "playing") {
        finishRecorded(afterJarvis.winner === "w" ? "win" : afterJarvis.winner === "b" ? "loss" : "draw");
      }
    }, 220);
  };

  const handleCheckersMove = (m: CheckersMove) => {
    if (thinking || checkers.status !== "playing" || checkers.turn !== "w") return;
    const token = matchTokenRef.current;
    setCheckersUndo((u) => [...u.slice(-23), checkers]);
    setCheckersHint(null);
    setHintText(null);

    const afterPlayer = applyCheckersMove(checkers, m);
    setCheckers(afterPlayer);
    if (m.promoted) sfx.promote();
    else if (m.captures.length > 0) sfx.capture();
    else sfx.move();

    if (afterPlayer.status !== "playing") {
      finishRecorded(afterPlayer.winner === "w" ? "win" : afterPlayer.winner === "b" ? "loss" : "draw");
      return;
    }

    setThinking(true);
    timerRef.current = window.setTimeout(() => {
      if (matchTokenRef.current !== token) return;
      const jm = chooseCheckersMove(afterPlayer, difficulty);
      if (!jm) {
        setThinking(false);
        return;
      }
      const afterJarvis = applyCheckersMove(afterPlayer, jm);
      setCheckers(afterJarvis);
      setThinking(false);
      if (jm.promoted) sfx.promote();
      else if (jm.captures.length > 0) sfx.capture();
      else sfx.move();

      if (afterJarvis.status !== "playing") {
        finishRecorded(afterJarvis.winner === "w" ? "win" : afterJarvis.winner === "b" ? "loss" : "draw");
      }
    }, 220);
  };

  const scheduleJarvisShot = (cur: BattleshipState, token: number) => {
    setThinking(true);
    timerRef.current = window.setTimeout(() => {
      if (matchTokenRef.current !== token) return;
      const rem = cur.playerShips.filter((s) => !s.sunk).map((s) => s.size);
      const cell = chooseBattleshipShot(cur.jarvisShots, rem, difficulty);
      const { state: next, outcome } = fireJarvisShot(cur, cell);
      setBattleship(next);
      if (outcome.result === "sunk") sfx.sunk();
      else if (outcome.result === "hit") sfx.hit();
      else sfx.splash();

      if (next.phase === "finished") {
        setThinking(false);
        finishRecorded(next.winner === "player" ? "win" : "loss");
        return;
      }
      if (next.turn === "jarvis") {
        scheduleJarvisShot(next, token);
      } else {
        setThinking(false);
      }
    }, 360);
  };

  const handleBattleshipFire = (cell: number) => {
    if (thinking || battleship.phase !== "playing" || battleship.turn !== "player") return;
    const token = matchTokenRef.current;
    setBsHintCell(null);
    setHintText(null);
    const { state: next, outcome } = firePlayerShot(battleship, cell);
    if (outcome.result === "repeat") return;
    setBattleship(next);
    if (outcome.result === "sunk") sfx.sunk();
    else if (outcome.result === "hit") sfx.hit();
    else sfx.splash();

    if (next.phase === "finished") {
      finishRecorded(next.winner === "player" ? "win" : "loss");
      return;
    }
    if (next.turn === "jarvis") {
      scheduleJarvisShot(next, token);
    }
  };

  const handleUndo = () => {
    if (thinking) return;
    if (game === "chess" && chessUndo.length > 0 && chess.status === "playing") {
      setChess(chessUndo[chessUndo.length - 1]!);
      setChessUndo((u) => u.slice(0, -1));
      setChessHint(null);
      setHintText(null);
    } else if (game === "checkers" && checkersUndo.length > 0 && checkers.status === "playing") {
      setCheckers(checkersUndo[checkersUndo.length - 1]!);
      setCheckersUndo((u) => u.slice(0, -1));
      setCheckersHint(null);
      setHintText(null);
    }
  };

  const handleHint = () => {
    if (thinking) return;
    if (game === "chess" && chess.status === "playing" && chess.turn === "w") {
      const h = hintChessMove(chess);
      if (h) {
        setChessHint(h.move);
        setHintText(h.text);
      }
    } else if (game === "checkers" && checkers.status === "playing" && checkers.turn === "w") {
      const h = hintCheckersMove(checkers);
      if (h) {
        setCheckersHint(h.move);
        setHintText(h.text);
      }
    } else if (game === "battleship" && battleship.phase === "playing" && battleship.turn === "player") {
      const h = hintBattleshipShot(battleship);
      if (h) {
        setBsHintCell(h.cell);
        setHintText(h.text);
      }
    }
  };

  const meta = GAME_META[game];
  const entry = stats[game];

  const isFinished =
    game === "chess"
      ? chess.status !== "playing"
      : game === "checkers"
        ? checkers.status !== "playing"
        : battleship.phase === "finished" || battleship.phase === "resigned";

  const outcomeText = (() => {
    if (!isFinished) return null;
    if (game === "chess") {
      if (chess.winner === "w") return { title: "Победа! Мат чёрным", sub: "Отличная партия.", won: true };
      if (chess.winner === "b") return { title: "Победа Джарвиса", sub: "Мат белым. Попробуете реванш?", won: false };
      return { title: "Ничья", sub: chess.status === "stalemate" ? "Пат на доске." : "Равная позиция.", won: false };
    }
    if (game === "checkers") {
      if (checkers.winner === "w") return { title: "Победа в шашки!", sub: "Чистая партия.", won: true };
      if (checkers.winner === "b") return { title: "Победа Джарвиса", sub: "Чёрные взяли верх.", won: false };
      return { title: "Ничья", sub: "30 тихих ходов без взятий.", won: false };
    }
    if (battleship.winner === "player") {
      return { title: "Флот противника потоплен!", sub: "Чистая морская победа.", won: true };
    }
    return { title: "Ваш флот потоплен", sub: "Джарвис добил последний корабль.", won: false };
  })();

  const statusPill = (() => {
    if (thinking) return "Джарвис думает…";
    if (isFinished) return outcomeText?.title ?? "Партия завершена";
    if (game === "chess") return chess.inCheck ? "Ваш ход · Шах!" : "Ваш ход · Белые";
    if (game === "checkers") return "Ваш ход · Белые";
    if (battleship.phase === "setup") return "Расставьте флот";
    return battleship.turn === "player" ? "Ваш выстрел" : "Ход Джарвиса…";
  })();

  const { announce } = useLiveAnnouncer();
  const prevStatusPill = useRef<string | null>(null);

  useEffect(() => {
    if (isFinished) {
      prevStatusPill.current = statusPill;
      return;
    }
    if (prevStatusPill.current === null) {
      prevStatusPill.current = statusPill;
      return;
    }
    if (prevStatusPill.current !== statusPill) {
      prevStatusPill.current = statusPill;
      announce(statusPill, "polite");
    }
  }, [statusPill, isFinished, announce]);

  useEffect(() => {
    if (hintText) {
      announce(hintText, "polite");
    }
  }, [hintText, announce]);

  const outcomeSummary = isFinished && outcomeText ? `${outcomeText.title}. ${outcomeText.sub}` : null;
  useEffect(() => {
    if (outcomeSummary) {
      announce(outcomeSummary, "polite");
    }
  }, [outcomeSummary, announce]);

  const canUndo =
    !thinking &&
    ((game === "chess" && chessUndo.length > 0 && chess.status === "playing") ||
      (game === "checkers" && checkersUndo.length > 0 && checkers.status === "playing"));

  const canHint =
    !thinking &&
    ((game === "chess" && chess.status === "playing" && chess.turn === "w") ||
      (game === "checkers" && checkers.status === "playing" && checkers.turn === "w") ||
      (game === "battleship" && battleship.phase === "playing" && battleship.turn === "player"));

  const rewardScore = (() => {
    if (game === "chess") {
      const base = chess.winner === "w" ? 60 : chess.winner === "draw" ? 30 : 15;
      return base + Math.min(30, chess.history.length);
    }
    if (game === "checkers") {
      const base = checkers.winner === "w" ? 50 : checkers.winner === "draw" ? 25 : 15;
      return base + Math.min(25, checkers.history.length);
    }
    const base = battleship.winner === "player" ? 60 : 20;
    return base + Math.min(30, Math.round(battleship.history.length / 2));
  })();

  const rewardNote = outcomeText
    ? `${outcomeText.title} · счёт ${entry.wins}:${entry.losses}${entry.draws ? ` (${entry.draws} нич.)` : ""}`
    : `${meta.title} завершена`;

  return (
    <div className="rs-board-game">
      <div className="rs-bg-bar">
        <div className="rs-bg-head">
          <h2>{meta.title}</h2>
          <span className="rs-bg-score">
            Вы {entry.wins} : {entry.losses} Джарвис
            {entry.draws > 0 ? ` · ${entry.draws} нич.` : ""}
          </span>
          <span className={`rs-bg-status${thinking ? " is-busy" : ""}`}>{statusPill}</span>
        </div>

        <div className="rs-bg-controls">
          <div className="rs-bg-diff" role="group" aria-label="Сложность">
            {(["easy", "medium", "hard"] as Difficulty[]).map((d) => (
              <button
                key={d}
                type="button"
                className={`rs-bg-seg${difficulty === d ? " is-on" : ""}`}
                title={DIFFICULTY_LABELS[d].sub}
                onClick={() => setDifficulty(d)}
              >
                {DIFFICULTY_LABELS[d].label}
              </button>
            ))}
          </div>

          {game !== "battleship" && (
            <>
              <button type="button" className="rs-bg-btn" disabled={!canUndo} onClick={handleUndo} title="Отменить ход">
                Отмена
              </button>
              <button type="button" className="rs-bg-btn" onClick={() => setFlipped((f) => !f)} title="Повернуть доску">
                Повернуть
              </button>
            </>
          )}

          <button type="button" className="rs-bg-btn" disabled={!canHint} onClick={handleHint} title="Подсказать ход">
            Подсказка
          </button>

          <button
            type="button"
            className="rs-bg-btn is-icon"
            onClick={toggleSfx}
            title={muted ? "Включить звуки доски" : "Выключить звуки доски"}
            aria-label={muted ? "Включить звуки доски" : "Выключить звуки доски"}
          >
            <Icon name={muted ? "muted" : "volume"} size={15} />
          </button>

          <button type="button" className="rs-bg-btn" onClick={newMatch}>
            Новая
          </button>
        </div>
      </div>

      {hintText && (
        <div className="rs-bg-hint">
          <span>{hintText}</span>
          <button type="button" onClick={() => setHintText(null)} aria-label="Скрыть подсказку">
            ×
          </button>
        </div>
      )}

      <div className={`rs-bg-stage${game === "battleship" ? " is-wide" : ""}`}>
        {game === "chess" && (
          <ChessBoard
            state={chess}
            flipped={flipped}
            disabled={thinking}
            hintMove={chessHint}
            onMove={handleChessMove}
          />
        )}
        {game === "checkers" && (
          <CheckersBoard
            state={checkers}
            flipped={flipped}
            disabled={thinking}
            hintMove={checkersHint}
            onMove={handleCheckersMove}
          />
        )}
        {game === "battleship" && (
          <BattleshipBoard
            state={battleship}
            disabled={thinking}
            hintCell={bsHintCell}
            onShuffleFleet={() => setBattleship((b) => ({ ...b, playerShips: randomFleet() }))}
            onUpdateFleet={(ships: Ship[]) => setBattleship((b) => ({ ...b, playerShips: ships }))}
            onStartBattle={() => setBattleship((b) => startBattleshipMatch(b))}
            onFire={handleBattleshipFire}
          />
        )}
      </div>

      {isFinished && outcomeText && (
        <div className={`rs-bg-finish${outcomeText.won ? " is-win" : ""}`}>
          <div>
            <b>{outcomeText.title}</b>
            <span>{outcomeText.sub}</span>
          </div>
          <div className="rs-bg-finish-actions">
            <button type="button" className="btn btn-ghost" onClick={newMatch}>
              Сыграть ещё
            </button>
            <button type="button" className="btn btn-primary" onClick={() => onDone(rewardScore, rewardNote)}>
              Забрать награду
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
