// One widget: its card and what is drawn on it. The same on the island and in
// a window of its own.

import type { ReactNode } from "react";
import { useSystem } from "../store/system";
import { useWeather } from "../store/weather";
import { Icon } from "../ui/Icon";
import { DayTile } from "./DayTile";
import type { Widget, WidgetPatch } from "./model";
import { PageFrame } from "./PageFrame";
import { PlayerTile } from "./PlayerTile";
import { ClockTile, CountdownTile, FocusTile, NoteTile } from "./tiles";
import { skyOf, WeatherTile } from "./WeatherTile";
import "./widgets.css";

interface Props {
  widget: Widget;
  island: boolean;
  onChange: (patch: WidgetPatch) => void;
  onDrag?: () => void;
  onMenu?: () => void;
  children?: ReactNode;
  /** The whole board stands without cards. */
  bare?: boolean;
}

function Inside({ widget, island, onChange, onDrag, onMenu }: Props) {
  switch (widget.kind) {
    case "player":
      return <PlayerTile size={widget.size} island={island} />;
    case "weather":
      return <WeatherTile size={widget.size} live={island} />;
    case "clock":
      return <ClockTile size={widget.size} />;
    case "day":
      return <DayTile size={widget.size} />;
    case "focus":
      return <FocusTile size={widget.size} />;
    case "note":
      return <NoteTile widget={widget} island={island} onChange={(config) => onChange({ config })} />;
    case "countdown":
      return <CountdownTile widget={widget} />;
    case "html":
      return <PageFrame widget={widget} onDrag={onDrag} onMenu={onMenu} />;
  }
}

/** A page that asks for the internet waits for the user's word. */
function AskNet({ widget, onChange }: { widget: Widget; onChange: Props["onChange"] }) {
  if (widget.kind !== "html" || widget.net || widget.hosts.length === 0) return null;
  const sites = widget.hosts.join(", ");
  return (
    <div className="w-net" role="group" aria-label={`Интернет для «${widget.title}»`}>
      <Icon name="globe" size={13} />
      <span title={sites}>{sites}</span>
      <button type="button" onClick={() => onChange({ net: true })}>
        Разрешить
      </button>
    </div>
  );
}

export function WidgetCard(props: Props) {
  const { widget } = props;
  const art = useSystem((s) => s.artworkRgb);
  const here = useWeather((s) => s.here);
  // Weather and music bring a colour of their own until the user picks one.
  const own = widget.color === "graphite";
  const look = props.bare
    ? "is-none"
    : own && widget.kind === "weather"
      ? skyOf(here)
      : own && widget.kind === "player"
        ? "is-art"
        : `is-${widget.color}`;
  return (
    <section
      className={`w-card kind-${widget.kind} ${look}`}
      aria-label={widget.title}
      style={{ ["--art" as string]: art ?? "88, 88, 100" }}
    >
      <Inside {...props} />
      <AskNet widget={widget} onChange={props.onChange} />
      {props.children}
    </section>
  );
}
