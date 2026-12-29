// The opened island: two tabs (Обзор, Полка; Звук opens from the headset chip)
// under a brow whose centre column belongs to JARVIS's eyes. «Обзор» holds the
// player, the week and the command bar. Alt+1, Alt+2 and a horizontal swipe
// switch tabs. The pin keeps the island open.

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState, type WheelEvent } from "react";
import { ipc, isTauri } from "../../lib/ipc";
import { useHub } from "../../store/hub";
import { type TopLevelDeck, useIsland } from "../../store/island";
import { usePrefs } from "../../store/prefs";
import { hasActiveMedia, useSystem } from "../../store/system";
import { useTts } from "../../store/tts";
import { toggleVoice, useVoice } from "../../store/voice";
import { deg, useWeather } from "../../store/weather";
import { instant, useInterfaceReducedMotion } from "../../styles/motion";
import { Icon } from "../../ui/Icon";
import { WeatherGlyph } from "../../ui/WeatherGlyph";
import { DECK_SPRING, deckFadeVariants, deckVariants, resolveSwipeDeck } from "../motion";
import { AgentMissionBar } from "./AgentMissionBar";
import { ClocksStrip } from "./ClocksStrip";
import { CommandBar } from "./CommandBar";
import { JobsStrip } from "./JobsStrip";
import { EqualizerBars, IdlePlayer, MediaCard } from "./MediaCard";
import { HeadsetChip, SoundDeck } from "./SoundDeck";
import { TrayDeck } from "./TrayDeck";
import { WeekCalendar } from "./WeekCalendar";

const DECKS: Array<{ id: TopLevelDeck; label: string }> = [
  { id: "nook", label: "Обзор" },
  { id: "tray", label: "Полка" },
];

function NookPlayer() {
  const media = useSystem((s) => s.media);
  const active = hasActiveMedia(media);
  return (
    <div className={`nook-left${active ? "" : " is-now"}`}>
      {active ? (
        <>
          <MediaCard media={media} />
          <NowLine compact />
        </>
      ) : (
        <>
          <NowLine />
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
      <div className="brow brow-split">
        <div className="brow-left" role="tablist" aria-label="Разделы острова">
          {DECKS.map((d) => {
            const active = peekDeck === d.id;
            return (
              <button
                key={d.id}
                type="button"
                role="tab"
                aria-selected={active}
                className={`deck-tab${active ? " is-active" : ""}`}
                onClick={() => setDeck(d.id)}
              >
                {active && (
                  <motion.span
                    layoutId="peek-deck-pill"
                    className="deck-tab-bg"
                    transition={reduced ? instant : { type: "spring", stiffness: 520, damping: 36 }}
                  />
                )}
                <span className="deck-tab-inner">
                  <span>{d.label}</span>
                  {d.id === "tray" && shelfCount > 0 && <span className="deck-tab-badge">{shelfCount}</span>}
                </span>
              </button>
            );
          })}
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

          <HeadsetChip />

          <button
            type="button"
            className="icon-btn icon-btn-sm"
            aria-label="Голосовой режим"
            title="Голосовой режим"
            onClick={() => {
              if (isTauri()) void toggleVoice();
              else {
                useVoice.setState({ state: "listening", error: null, userLine: "", assistantLine: "" });
                setIsland({ voiceOpen: true });
              }
            }}
          >
            <Icon name="mic" size={14} />
          </button>
          <button
            type="button"
            className="icon-btn icon-btn-sm"
            aria-label="Открыть чат"
            title="Рабочее пространство"
            onClick={() => setIsland({ workspaceOpen: true })}
          >
            <Icon name="chat" size={14} />
          </button>
          <button
            type="button"
            className="icon-btn icon-btn-sm"
            aria-label="Настройки"
            title="Настройки Джарвиса"
            onClick={() => void ipc.settings.open()}
          >
            <Icon name="settings" size={14} />
          </button>
          <button
            type="button"
            className={`icon-btn icon-btn-sm pin-btn${pinned ? " is-on" : ""}`}
            aria-label={pinned ? "Открепить остров" : "Закрепить остров открытым"}
            aria-pressed={pinned}
            title={pinned ? "Открепить: остров снова будет закрываться сам" : "Закрепить: остров останется открытым"}
            onClick={togglePinned}
          >
            <Icon name={pinned ? "pinned" : "pin"} size={14} />
          </button>
        </div>
      </div>

      <AgentMissionBar />
      <JobsStrip />
      <ClocksStrip />

      {/* Main Deck Stage */}
      <div className="peek-stage">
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
              <>
                <div className="nook-split">
                  <NookPlayer />

                  <div className="nook-right">
                    <WeekCalendar />
                  </div>
                </div>
                <CommandBar />
              </>
            )}

            {peekDeck === "tray" && <TrayDeck />}
            {peekDeck === "sound" && <SoundDeck />}
          </motion.div>
        </AnimatePresence>
      </div>
    </div>
  );
}

/** Time, date and the weather where the user is. Without music it is the
 *  column's face (big light clock, date, weather line); with music it shrinks
 *  to one quiet mono line under the player. The weather opens the full card. */
function NowLine({ compact = false }: { compact?: boolean }) {
  const here = useWeather((s) => s.here);
  const loadHere = useWeather((s) => s.loadHere);
  const show = useWeather((s) => s.show);
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    void loadHere();
  }, [loadHere]);
  useEffect(() => {
    // Tick on the minute, not every second.
    let t = window.setTimeout(
      function tick() {
        setNow(new Date());
        t = window.setTimeout(tick, 60_000 - (Date.now() % 60_000) + 50);
      },
      60_000 - (Date.now() % 60_000) + 50,
    );
    return () => window.clearTimeout(t);
  }, []);
  const time = now.toLocaleTimeString("ru-RU", { hour: "2-digit", minute: "2-digit" });
  if (compact) {
    const short = now.toLocaleDateString("ru-RU", { weekday: "short", day: "numeric", month: "short" });
    return (
      <div className="now-strip">
        <span className="now-strip-time">{time}</span>
        <span className="now-strip-dot" aria-hidden="true" />
        <span className="now-strip-date">{short.replace(/\.$/, "")}</span>
        {here && (
          <button type="button" className="now-strip-wx" onClick={() => show(here)} title="Погода подробнее">
            <WeatherGlyph kind={here.kind} night={!here.isDay} size={12} />
            <span>{deg(here.temp)}</span>
          </button>
        )}
      </div>
    );
  }
  const weekday = now.toLocaleDateString("ru-RU", { weekday: "long" });
  const day = now.toLocaleDateString("ru-RU", { day: "numeric", month: "long" });
  return (
    <div className="now-face">
      <div className="now-face-date">
        <span className="now-face-weekday">{weekday}</span>
        <span>{day}</span>
      </div>
      <div className="now-face-time">{time}</div>
      {here && (
        <button type="button" className="now-face-wx" onClick={() => show(here)} title="Погода подробнее">
          <WeatherGlyph kind={here.kind} night={!here.isDay} size={15} />
          <span className="now-face-temp">{deg(here.temp)}</span>
          <span className="now-face-text">{here.text.toLowerCase()}</span>
          <span className="now-face-range">
            {deg(here.today.max)} / {deg(here.today.min)}
          </span>
        </button>
      )}
    </div>
  );
}
