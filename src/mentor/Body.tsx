// The body options: a three-move workout (reps you confirm, holds that
// count down) and one minute of cyclic sighing — two quick inhales through
// the nose, one long exhale (Balban et al., Cell Reports Medicine 2023).

import { useEffect, useState } from "react";
import { useAsyncData } from "../lib/useAsyncData";
import { mentorIpc } from "../store/mentor";
import { AsyncErrorBanner } from "../ui/AsyncErrorBanner";
import { useLiveAnnouncer } from "../ui/LiveAnnouncer";

const WORKOUT_MILESTONES = new Set([10, 5, 3, 1]);

export function Workout({ onDone }: { onDone: (moves: number) => void }) {
  const workoutState = useAsyncData(() => mentorIpc.workout(), []);
  const moves = workoutState.status === "ready" ? workoutState.data : null;
  const [i, setI] = useState(0);
  const [left, setLeft] = useState<number | null>(null);
  const [done, setDone] = useState(0);
  const { announce } = useLiveAnnouncer();
  const move = moves?.[i];
  const total = move?.seconds ?? 0;

  useEffect(() => {
    if (!move) return;
    const target = move.reps ? `${move.reps} повторений` : `${move.seconds} секунд`;
    announce(`${move.title}. ${target}`, "polite");
  }, [i, move, announce]);

  useEffect(() => {
    if (left === null || left <= 0) return;
    if (left === total || WORKOUT_MILESTONES.has(left)) {
      announce(`Осталось ${left} секунд`, "polite");
    }
  }, [left, total, announce]);
  const advance = (counted: boolean) => {
    const n = done + (counted ? 1 : 0);
    setDone(n);
    setLeft(null);
    if (!moves || i + 1 >= moves.length) onDone(n);
    else setI(i + 1);
  };
  // biome-ignore lint/correctness/useExhaustiveDependencies: intentional dependency list for effect/memo timing
  useEffect(() => {
    if (left === null) return;
    if (left <= 0) {
      advance(true);
      return;
    }
    const id = window.setTimeout(() => setLeft(left - 1), 1000);
    return () => window.clearTimeout(id);
  }, [left]);
  if (workoutState.status === "loading") return <div className="rs-loading">Готовлю разминку…</div>;
  if (workoutState.status === "error") {
    return <AsyncErrorBanner title="Не удалось загрузить разминку" detail={workoutState.error} onRetry={workoutState.retry} />;
  }
  if (!moves || !move) return <div className="rs-loading">Готовлю разминку…</div>;
  return (
    <div className="rs-body-screen">
      <ol className="steps rs-moves">
        {moves.map((m, k) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: static positional list/grid where order never changes
          <li key={k} className={`step${k < i ? " is-done" : k === i ? " is-run" : ""}`}>
            <span className="mark" aria-hidden="true" />
            <span className="step-text">
              <b>{m.title}</b>
              <small>{m.reps ? `${m.reps} раз · ${m.hint}` : `${m.seconds} секунд · ${m.hint}`}</small>
            </span>
          </li>
        ))}
      </ol>
      <div className="rs-move">
        {move.reps ? (
          <>
            <div className="rs-move-big">{move.reps}</div>
            <div className="rs-move-unit">повторений</div>
            <button type="button" className="btn btn-primary" onClick={() => advance(true)}>
              Сделал
            </button>
          </>
        ) : (
          <>
            <div className="rs-ring" style={{ ["--p" as string]: left === null ? 1 : left / Math.max(1, total) }}>
              <span>{left ?? total}</span>
            </div>
            <div className="rs-move-unit">секунд</div>
            {left === null && (
              <button type="button" className="btn btn-primary" onClick={() => setLeft(total)}>
                Старт
              </button>
            )}
          </>
        )}
        <button type="button" className="rs-link" onClick={() => advance(false)}>
          Пропустить
        </button>
      </div>
    </div>
  );
}

const PHASES = [
  { label: "Вдох носом", ms: 2000, scale: 0.8 },
  { label: "Ещё короткий вдох", ms: 1000, scale: 1 },
  { label: "Долгий выдох ртом", ms: 5000, scale: 0.35 },
];
const CYCLES = 6;

export function Breath({ onDone }: { onDone: () => void }) {
  const [step, setStep] = useState(-1);
  const { announce } = useLiveAnnouncer();
  useEffect(() => {
    if (step < 0) return;
    if (step >= CYCLES * PHASES.length) {
      onDone();
      return;
    }
    const id = window.setTimeout(() => setStep(step + 1), PHASES[step % PHASES.length]!.ms);
    return () => window.clearTimeout(id);
  }, [step, onDone]);
  const phase = step >= 0 && step < CYCLES * PHASES.length ? PHASES[step % PHASES.length]! : null;

  useEffect(() => {
    if (!phase) return;
    const phaseIndex = step % PHASES.length;
    const cycle = Math.min(CYCLES, Math.floor(step / PHASES.length) + 1);
    const cue = phaseIndex === 0 ? `${phase.label}. Цикл ${cycle} из ${CYCLES}` : phase.label;
    announce(cue, "polite");
  }, [step, phase, announce]);
  return (
    <div className="rs-breath">
      <div
        className="rs-breath-orb"
        style={{ transform: `scale(${phase?.scale ?? 0.45})`, transitionDuration: `${phase?.ms ?? 600}ms` }}
      />
      <div className="rs-breath-text">
        {phase ? (
          <>
            <b>{phase.label}</b>
            <span>
              Цикл {Math.min(CYCLES, Math.floor(step / PHASES.length) + 1)} из {CYCLES}
            </span>
          </>
        ) : (
          <>
            <b>Циклический вздох</b>
            <span>Два вдоха носом, один длинный выдох. Минута — и пульс ниже, голова яснее.</span>
            <button type="button" className="btn btn-primary" onClick={() => setStep(0)}>
              Начать
            </button>
          </>
        )}
      </div>
    </div>
  );
}
