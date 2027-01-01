// The weather where the user is: the sky of this hour is the tile's colour.

import { useEffect } from "react";
import { deg, useWeather, type Weather, type WeatherKind } from "../store/weather";
import { WeatherGlyph } from "../ui/WeatherGlyph";
import cloud from "./art/cloud.webp";
import fog from "./art/fog.webp";
import moon from "./art/moon.webp";
import partlyDay from "./art/partly_day.webp";
import partlyNight from "./art/partly_night.webp";
import rain from "./art/rain.webp";
import snow from "./art/snow.webp";
import storm from "./art/storm.webp";
import sun from "./art/sun.webp";
import type { WidgetSize } from "./model";

const ART: Record<Exclude<WeatherKind, "clear" | "partly">, string> = { cloud, fog, rain, snow, storm };

export function weatherArt(kind: WeatherKind, isDay: boolean): string {
  if (kind === "clear") return isDay ? sun : moon;
  if (kind === "partly") return isDay ? partlyDay : partlyNight;
  return ART[kind];
}

/** Which sky the tile is painted with. */
export function skyOf(w: Weather | null): string {
  if (!w) return "is-sky-night";
  const grey = w.kind === "cloud" || w.kind === "fog" || w.kind === "rain" || w.kind === "storm";
  if (!w.isDay) return grey ? "is-sky-murk" : "is-sky-night";
  return grey ? "is-sky-grey" : w.kind === "snow" ? "is-sky-snow" : "is-sky-day";
}

export function WeatherTile({ size, live }: { size: WidgetSize; live: boolean }) {
  const w = useWeather((s) => s.here);
  const load = useWeather((s) => s.loadHere);
  const show = useWeather((s) => s.show);
  useEffect(() => {
    void load();
    const t = window.setInterval(() => void load(), 15 * 60_000);
    return () => window.clearInterval(t);
  }, [load]);

  if (!w) {
    return (
      <div className={`w-weather is-${size}`}>
        <span className="w-weather-none">Погода загружается</span>
      </div>
    );
  }
  const city = w.place.city || w.place.country;
  const body = (
    <>
      <img className="w-weather-art" src={weatherArt(w.kind, w.isDay)} alt="" draggable={false} />
      <span className="w-weather-now">
        <span className="w-weather-temp">{deg(w.temp)}</span>
        <span className="w-weather-text">{w.text}</span>
        {size === "l" && (
          <span className="w-weather-text">
            {city}, от {deg(w.today.min)} до{"\u00a0"}
            {deg(w.today.max)}
          </span>
        )}
      </span>
      {size !== "s" && (
        <span className="w-weather-hours">
          {w.hours.slice(0, size === "l" ? 6 : 3).map((h) => (
            <span key={h.time}>
              <span>{h.time}</span>
              <WeatherGlyph kind={h.kind} night={!w.isDay} size={18} />
              <b>{deg(h.temp)}</b>
            </span>
          ))}
        </span>
      )}
    </>
  );
  // On the island a press opens the big card; a window of its own has none.
  return live ? (
    <button type="button" className={`w-weather is-${size}`} title={`${city}: ${w.text}`} onClick={() => show(w)}>
      {body}
    </button>
  ) : (
    <div className={`w-weather is-${size}`}>{body}</div>
  );
}
