// Settings → Голос: two ways to speak and two ways to hear, one card each.

import { motion } from "motion/react";
import type { ReactNode } from "react";
import { tone } from "../lib/tone";
import { springs } from "../styles/motion";
import { Icon, type IconName } from "../ui/Icon";
import { LiveAudioBars, WsIcon } from "../workspace/WorkspaceIcons";
import { Segmented } from "./controls";
import {
  activeRecogniser,
  isOfflineVoice,
  isVoiceChosen,
  OFFLINE_VOICES,
  ONLINE_VOICES,
  RECOGNISERS,
  type RecogniserId,
  type SpeechLanguage,
  type VoiceChoice,
} from "./voiceChoices";

function EngineCard({
  group,
  chosen,
  disabled,
  icon,
  name,
  tag,
  text,
  onPick,
  children,
}: {
  /** Shared by the cards of one choice: the frame slides between them. */
  group: string;
  chosen: boolean;
  disabled?: boolean;
  icon: IconName;
  name: string;
  tag: string;
  text: ReactNode;
  onPick: () => void;
  children?: ReactNode;
}) {
  return (
    <div className={`engine${chosen ? " is-chosen" : ""}${disabled ? " is-off" : ""}`}>
      {chosen && (
        <motion.span
          className="engine-frame"
          layoutId={`engine-${group}`}
          transition={springs.shell}
          aria-hidden="true"
        />
      )}
      <button
        type="button"
        role="radio"
        aria-checked={chosen}
        className="engine-pick"
        disabled={disabled}
        onClick={onPick}
      >
        <span className="engine-icon" aria-hidden="true">
          <Icon name={icon} size={18} />
        </span>
        <span className="engine-head">
          <span className="engine-name">{name}</span>
          <span className="engine-tag">{tag}</span>
        </span>
        <span className="engine-text">{text}</span>
      </button>
      {children && <div className="engine-foot">{children}</div>}
    </div>
  );
}

export function VoiceCards({
  value,
  offlineOnly,
  offlineReady,
  playing,
  onPick,
  onPlay,
  onStop,
  download,
}: {
  value: string;
  /** Local mode: assistant text must not leave the computer. */
  offlineOnly: boolean;
  offlineReady: boolean;
  /** Voice id being played, if any. */
  playing: string | null;
  onPick: (id: string) => void;
  onPlay: (id: string) => void;
  onStop: () => void;
  /** Download control of the offline voice. */
  download: ReactNode;
}) {
  const offline = offlineOnly || isOfflineVoice(value);
  const chips = (voices: readonly VoiceChoice[], enabled: boolean) => (
    <div className="engine-voices">
      {voices.map((v) => {
        const on = enabled && isVoiceChosen(v.id, value, offlineOnly);
        const live = playing === v.id;
        return (
          <span key={v.id} className={`engine-voice${on ? " is-on" : ""}${live ? " is-live" : ""}`}>
            <button type="button" aria-pressed={on} disabled={!enabled} onClick={() => onPick(v.id)}>
              {v.name}
            </button>
            <button
              type="button"
              className="engine-play"
              disabled={!enabled}
              aria-label={live ? `Остановить: ${v.name}` : `Прослушать: ${v.name}`}
              onClick={() => (live ? onStop() : onPlay(v.id))}
            >
              {live ? <LiveAudioBars active /> : <WsIcon name="play" size={11} />}
            </button>
          </span>
        );
      })}
    </div>
  );
  return (
    <div className="engines" role="radiogroup" aria-label="Голос Джарвиса">
      <EngineCard
        group="voice"
        chosen={!offline}
        disabled={offlineOnly}
        icon="globe"
        name="Онлайн"
        tag="Живее"
        text={
          offlineOnly
            ? "В режиме «На компьютере» текст ответа никуда не отправляется, поэтому этот голос выключен."
            : "Нейроголоса Microsoft, бесплатно и без ключа. Если сеть пропала, договорит голос с компьютера."
        }
        onPick={() => onPick(ONLINE_VOICES[0].id)}
      >
        {chips(ONLINE_VOICES, !offlineOnly)}
      </EngineCard>
      <EngineCard
        group="voice"
        chosen={offline}
        icon="laptop"
        name="На компьютере"
        tag="Без сети"
        text="Pokka начинает говорить почти сразу и прямо здесь: интернет не нужен, текст ответа остаётся на компьютере."
        onPick={() => onPick(OFFLINE_VOICES[0].id)}
      >
        {offlineReady ? chips(OFFLINE_VOICES, true) : download}
      </EngineCard>
    </div>
  );
}

function Meter({ label, level }: { label: string; level: number }) {
  return (
    <span className="engine-meter">
      <span>{label}</span>
      <span className="engine-dots" role="img" aria-label={`${level} из 5`}>
        {[1, 2, 3, 4, 5].map((i) => (
          <i key={i} className={i <= level ? "is-on" : undefined} />
        ))}
      </span>
    </span>
  );
}

export function RecogniserCards({
  value,
  language,
  installed,
  vy,
  onPick,
  onLanguage,
  renderDownload,
}: {
  value: RecogniserId;
  language: SpeechLanguage;
  installed: (id: RecogniserId) => boolean;
  vy: boolean;
  onPick: (id: RecogniserId) => void;
  onLanguage: (language: SpeechLanguage) => void;
  renderDownload: (id: RecogniserId) => ReactNode;
}) {
  const active = activeRecogniser(value, installed);
  return (
    <>
      <div className="engines" role="radiogroup" aria-label="Распознавание речи">
        {RECOGNISERS.map((r) => (
          <EngineCard
            key={r.id}
            group="recogniser"
            chosen={value === r.id}
            icon={r.icon}
            name={r.name}
            tag={r.tag}
            text={r.text}
            onPick={() => onPick(r.id)}
          >
            <div className="engine-meters">
              <Meter label="Скорость" level={r.speed} />
              <Meter label="В шуме" level={r.noise} />
            </div>
            {renderDownload(r.id)}
          </EngineCard>
        ))}
      </div>
      {active && active !== value && (
        <p className="note">
          Пока выбранная модель не скачана, {tone(vy, "вас", "тебя")} слушает{" "}
          {RECOGNISERS.find((r) => r.id === active)?.name}.
        </p>
      )}
      {value === "tinyasr" && (
        <div className="engine-language">
          <span>Язык речи</span>
          <Segmented<SpeechLanguage>
            label="Язык речи"
            value={language}
            options={[
              { id: "ru", label: "Русский" },
              { id: "en", label: "English" },
              { id: "uk", label: "Українська" },
            ]}
            onChange={onLanguage}
          />
        </div>
      )}
    </>
  );
}
