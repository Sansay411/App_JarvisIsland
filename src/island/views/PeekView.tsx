// The opened island: two tabs in words (Обзор, Полка; Звук opens from the headset
// chip), the face in the middle, chat and settings on the right. «Обзор» holds
// the cover and the day. The chat line is under every deck (`AskView`).
// Alt+1, Alt+2 and a horizontal swipe switch tabs. The pin shows up under the
// pointer and stays when it is on.

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState, type WheelEvent } from "react";
import { ipc } from "../../lib/ipc";
import { useAsk } from "../../store/ask";
import { useHub } from "../../store/hub";
import { type TopLevelDeck, useIsland } from "../../store/island";
import { usePrefs } from "../../store/prefs";
import { hasActiveMedia, useSystem } from "../../store/system";
import { useTts } from "../../store/tts";
import { instant, useInterfaceReducedMotion } from "../../styles/motion";
import { Icon } from "../../ui/Icon";
import { DECK_SPRING, deckFadeVariants, deckVariants, resolveSwipeDeck } from "../motion";
import { AgentMissionBar } from "./AgentMissionBar";
import { AskView } from "./AskView";
import { ClocksStrip } from "./ClocksStrip";
import { DayView } from "./DayView";
import { JobsStrip } from "./JobsStrip";
import { EqualizerBars, IdlePlayer, MediaCard } from "./MediaCard";
import { HeadsetChip, SoundDeck } from "./SoundDeck";
import { TrayDeck } from "./TrayDeck";
import "./peek.css";

const DECKS: Array<{ id: TopLevelDeck; label: string }> = [
  { id: "nook", label: "Обзор" },
  { id: "tray", label: "Полка" },
];

function NookPlayer() {
  const media = useSystem((s) => s.media);
  const active = hasActiveMedia(media);
  return (
    <div className={`pk-left${active ? "" : " is-now"}`}>
      {active ? (
        <MediaCard media={media} />
      ) : (
        <>
          <Clock />
          <IdlePlayer />
        </>
      )}
    </div>
  );
}

export function PeekView() {
  const peekDeck = useIsland((s) => s.peekDeck);
  const lastTopDeck = useIsland((s) => s.lastTopDeck);
  const setIsland = useIsland((s) => s.set);
  const setDeck = useIsland((s) => s.setDeck);
  const deckDir = useIsland((s) => s.deckDir);
  const pinned = useIsland((s) => s.pinned);
  const talking = useAsk((s) => s.from !== null);
  const togglePinned = useIsland((s) => s.togglePinned);
  const reduced = useInterfaceReducedMotion(usePrefs((s) => s.reduceMotion));

  const shelfCount = useHub((s) => s.shelf.length);

  const ttsSpeaking = useTts((s) => s.speaking);
  const stopTts = useTts((s) => s.stop);

  // Alt+1, Alt+2 switch tabs.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.altKey) return;
      const idx = Number(e.key) - 1;
      if (idx >= 0 && idx < DECKS.length) {
        e.preventDefault();
        setDeck(DECKS[idx]!.id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setDeck]);

  // Horizontal trackpad swipe switches decks with debounce.
  const wheelLock = useRef(0);
  const onWheel = (e: WheelEvent<HTMLDivElement>) => {
    if (Math.abs(e.deltaX) < 28 || Math.abs(e.deltaX) <= Math.abs(e.deltaY)) return;
    const now = performance.now();
    if (now - wheelLock.current < 320) return;
    wheelLock.current = now;
    const next = resolveSwipeDeck(peekDeck, lastTopDeck, e.deltaX);
    if (next) setDeck(next);
  };

  return (
    <div className="view view-peek" onWheel={onWheel}>
      {/* Top Brow: 3-column grid reserving an untouchable 72px center slot for Eyes.tsx */}
      <div className="brow brow-split pk-brow">
        <div className="brow-left">
          <div className="pk-tabs" role="tablist" aria-label="Разделы острова">
            {DECKS.map((d) => {
              const active = peekDeck === d.id;
              return (
                <button
                  key={d.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  aria-label={d.id === "tray" && shelfCount > 0 ? `${d.label}, вещей: ${shelfCount}` : d.label}
                  className={`pk-tab${active ? " is-active" : ""}`}
                  onClick={() => {
                    useAsk.getState().close();
                    setDeck(d.id);
                  }}
                >
                  {active && (
                    <motion.span
                      layoutId="peek-deck-pill"
                      className="pk-tab-bg"
                      transition={reduced ? instant : { type: "spring", stiffness: 520, damping: 36 }}
                    />
                  )}
                  <span className="pk-tab-word">{d.label}</span>
                  {d.id === "tray" && shelfCount > 0 && <span className="pk-tab-count">{shelfCount}</span>}
                </button>
              );
            })}
          </div>
        </div>

        {/* Center 72px clear zone for JARVIS's Eyes */}
        <div className="brow-eyes-slot" aria-hidden="true" />

        <div className="brow-right">
          {ttsSpeaking ? (
            <button
              type="button"
              className="brow-live-pill is-tts"
              title="Остановить озвучку"
              onClick={() => void stopTts()}
            >
              <EqualizerBars playing accent="amber" />
              <span>Стоп</span>
            </button>
          ) : null}

          <button
            type="button"
            className={`pk-btn pk-pin${pinned ? " is-on" : ""}`}
            aria-label={pinned ? "Открепить остров" : "Закрепить остров открытым"}
            aria-pressed={pinned}
            title={pinned ? "Открепить: остров снова будет закрываться сам" : "Закрепить: остров останется открытым"}
            onClick={togglePinned}
          >
            <Icon name={pinned ? "pinned" : "pin"} size={14} />
          </button>

          <HeadsetChip />

          <button
            type="button"
            className="pk-btn"
            aria-label="Открыть чат"
            title="Чат"
            onClick={() => setIsland({ workspaceOpen: true })}
          >
            <Icon name="chat" size={15} />
          </button>
          <button
            type="button"
            className="pk-btn"
            aria-label="Настройки"
            title="Настройки Джарвиса"
            onClick={() => void ipc.settings.open()}
          >
            <Icon name="settings" size={15} />
          </button>
        </div>
      </div>

      {/* A talk open below tells the same steps itself. */}
      {!talking && <AgentMissionBar />}
      <JobsStrip />
      <ClocksStrip />

      {/* Main Deck Stage */}
      <div className="peek-stage">
        <AskView>
          <AnimatePresence mode="popLayout" initial={false} custom={deckDir}>
            <motion.div
              key={peekDeck}
              data-deck={peekDeck}
              className="peek-deck-pane"
              custom={deckDir}
              variants={reduced ? deckFadeVariants : deckVariants}
              initial="enter"
              animate="center"
              exit="exit"
              transition={reduced ? instant : DECK_SPRING}
            >
              {peekDeck === "nook" && (
                <div className="pk-nook">
                  <NookPlayer />
                  <DayView />
                </div>
              )}

              {peekDeck === "tray" && <TrayDeck />}
              {peekDeck === "sound" && <SoundDeck />}
            </motion.div>
          </AnimatePresence>
        </AskView>
      </div>
    </div>
  );
}

/** Without music the column's face is the time. */
function Clock() {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    // Tick on the minute, not every second.
    let t = 0;
    const plan = () => {
      t = window.setTimeout(
        () => {
          setNow(new Date());
          plan();
        },
        60_000 - (Date.now() % 60_000) + 50,
      );
    };
    plan();
    return () => window.clearTimeout(t);
  }, []);
  return <time className="pk-clock">{now.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" })}</time>;
}
