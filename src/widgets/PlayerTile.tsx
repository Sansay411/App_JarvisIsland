// The player. The music colours the whole tile: the cover lies blurred behind
// it. Nothing playing: the last track waits with a button to go on.

import { useSyncExternalStore } from "react";
import {
  Artwork,
  mediaSourceName,
  ScrubTimeline,
  sourceLabel,
  usePosition,
  useTransport,
  useWheelVolume,
} from "../island/views/MediaCard";
import type { MediaState } from "../lib/types";
import { getLastTrack, hasActiveMedia, onLastTrack, useSystem } from "../store/system";
import { Icon } from "../ui/Icon";
import type { WidgetSize } from "./model";

const COVER: Record<WidgetSize, number> = { s: 0, m: 68, l: 92 };
/** A window is taller than a tile of the same size. */
const COVER_WINDOW: Record<WidgetSize, number> = { s: 0, m: 132, l: 176 };

function Playing({ media, size, island }: { media: MediaState; size: WidgetSize; island: boolean }) {
  const { run, busy, error, nudge } = useTransport();
  const art = useSystem((s) => s.artwork);
  const volume = useWheelVolume();
  const pos = usePosition(media);
  const playing = media.status === "playing";
  const cover = art && art.trackKey === media.trackKey ? art.dataUrl : null;
  const sub = error ?? (media.artist || media.album || mediaSourceName(media.sourceApp, media.site));
  const total = media.durationMs ?? 0;

  return (
    <div className={`w-player is-${size}${playing ? " is-playing" : ""}`} onWheel={volume.onWheel}>
      {cover && <img key={`air-${media.trackKey}`} className="w-player-air" src={cover} alt="" draggable={false} />}
      {volume.pill}
      {size !== "s" && (
        <Artwork size={(island ? COVER : COVER_WINDOW)[size]} radius={size === "l" ? 20 : 16} showBadge nudge={nudge} />
      )}
      <div className="w-player-words" key={`words-${media.trackKey}`}>
        <span className="w-player-title" title={media.title}>
          {media.title || "Без названия"}
        </span>
        <span className="w-player-sub" title={sub}>
          {sub}
        </span>
      </div>
      <div className="w-player-keys">
        <button
          type="button"
          className="w-key"
          aria-label="Предыдущий трек"
          disabled={!media.canPrevious || busy !== null}
          onClick={() => void run("previous")}
        >
          <Icon name="previous" size={size === "l" ? 20 : 16} />
        </button>
        <button
          type="button"
          className="w-key is-main"
          aria-label={playing ? "Пауза" : "Воспроизвести"}
          disabled={!media.canToggle || busy !== null}
          onClick={() => void run("play_pause")}
        >
          <Icon name={playing ? "pause" : "play"} size={size === "l" ? 20 : 16} />
        </button>
        <button
          type="button"
          className="w-key"
          aria-label="Следующий трек"
          disabled={!media.canNext || busy !== null}
          onClick={() => void run("next")}
        >
          <Icon name="next" size={size === "l" ? 20 : 16} />
        </button>
      </div>
      {pos !== null && total > 0 && size === "l" && <ScrubTimeline posMs={pos} durationMs={total} />}
      {pos !== null && total > 0 && size !== "l" && (
        <span className="w-player-line" aria-hidden="true">
          <span style={{ transform: `scaleX(${Math.min(1, pos / total)})` }} />
        </span>
      )}
    </div>
  );
}

function Waiting({ size, island }: { size: WidgetSize; island: boolean }) {
  const last = useSyncExternalStore(onLastTrack, getLastTrack);
  const { run, busy, error } = useTransport();
  const cover = (island ? COVER : COVER_WINDOW)[size];
  const sub = error ?? (last ? last.artist || sourceLabel(last.sourceApp) : "Ничего не играет");
  return (
    <div className={`w-player is-idle is-${size}`}>
      {last?.art && <img className="w-player-air" src={last.art} alt="" draggable={false} />}
      {size !== "s" && (
        <span className="w-player-last" style={{ width: cover, height: cover }} aria-hidden="true">
          {last?.art ? <img src={last.art} alt="" draggable={false} /> : <Icon name="music" size={24} />}
        </span>
      )}
      <div className="w-player-words">
        <span className="w-player-title">{last?.title || "Музыка"}</span>
        <span className="w-player-sub" title={sub}>
          {sub}
        </span>
      </div>
      <div className="w-player-keys">
        <button
          type="button"
          className="w-key is-main"
          aria-label={last ? "Продолжить" : "Включить музыку"}
          title={last ? "Продолжить" : "Включить музыку"}
          disabled={busy !== null}
          onClick={() => void run("play")}
        >
          <Icon name="play" size={size === "l" ? 20 : 16} />
        </button>
      </div>
    </div>
  );
}

export function PlayerTile({ size, island }: { size: WidgetSize; island: boolean }) {
  const media = useSystem((s) => s.media);
  return hasActiveMedia(media) ? (
    <Playing media={media} size={size} island={island} />
  ) : (
    <Waiting size={size} island={island} />
  );
}
