// What stands under the board while it is arranged. Nothing chosen: widgets to
// add and how the board looks. A tile chosen: everything about this tile, in
// words.

import { useEffect, useState, type WheelEvent } from "react";
import { islandInputHandlers } from "../store/island";
import { useWidgets } from "../store/widgets";
import { Icon } from "../ui/Icon";
import { widgetArt } from "./art";
import { KINDS } from "./kinds";
import {
  type BoardLook,
  COLORS,
  countdownOf,
  LOOKS,
  SIZES,
  type Widget,
  type WidgetColor,
  type WidgetKind,
  type WidgetPatch,
  type WidgetPlace,
} from "./model";

export function Choice<T extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: T;
  options: readonly { id: T; name: string }[];
  onChange: (id: T) => void;
}) {
  return (
    <div className="w-choice" role="group" aria-label={label}>
      {options.map((o) => (
        <button key={o.id} type="button" aria-pressed={o.id === value} onClick={() => onChange(o.id)}>
          {o.name}
        </button>
      ))}
    </div>
  );
}

/** Weather and music are painted by themselves until a colour is picked. */
const ownColor = (c: WidgetColor, kind: WidgetKind) => c === "graphite" && (kind === "weather" || kind === "player");
const colorName = (c: (typeof COLORS)[number], kind: WidgetKind) => (ownColor(c.id, kind) ? "Свой цвет" : c.label);

/** Colours as dots; the name of the one under the pointer stands beside them. */
export function Colors({
  kind,
  value,
  onChange,
}: {
  kind: WidgetKind;
  value: WidgetColor;
  onChange: (c: WidgetColor) => void;
}) {
  const [over, setOver] = useState<WidgetColor | null>(null);
  const named = COLORS.find((c) => c.id === (over ?? value));
  return (
    <div className="w-colors" role="group" aria-label="Цвет">
      {COLORS.map((c) => (
        <button
          key={c.id}
          type="button"
          className={`ww-color is-${ownColor(c.id, kind) ? "own" : c.id}`}
          aria-pressed={value === c.id}
          aria-label={colorName(c, kind)}
          onPointerEnter={() => setOver(c.id)}
          onPointerLeave={() => setOver(null)}
          onClick={() => onChange(c.id)}
        />
      ))}
      <span className="w-colors-name" aria-hidden="true">
        {named && colorName(named, kind)}
      </span>
    </div>
  );
}

/** The date and the words of a countdown, kept when the field is left. */
function CountFields({ w, change }: { w: Widget; change: (p: WidgetPatch) => void }) {
  const c = countdownOf(w.config, new Date());
  const [label, setLabel] = useState(c.label);
  useEffect(() => setLabel(c.label), [c.label]);
  const keys = islandInputHandlers();
  return (
    <>
      <input
        type="date"
        className="w-field"
        aria-label="До какой даты"
        value={c.date.slice(0, 10)}
        onFocus={keys.onFocus}
        onBlur={keys.onBlur}
        onChange={(e) =>
          e.target.value && change({ config: { ...c, date: `${e.target.value}T${c.date.slice(11, 16) || "00:00"}` } })
        }
      />
      <input
        className="w-field is-words"
        aria-label="Подпись"
        placeholder="Подпись"
        maxLength={60}
        value={label}
        onFocus={keys.onFocus}
        onBlur={() => {
          keys.onBlur();
          if (label !== c.label) change({ config: { ...c, label } });
        }}
        onChange={(e) => setLabel(e.target.value)}
        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      />
    </>
  );
}

/** A mouse wheel scrolls a row that is longer than the panel. */
const sideways = (e: WheelEvent<HTMLDivElement>) => {
  if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) e.currentTarget.scrollLeft += e.deltaY;
};

/** Widgets to add, as pictures with names: taken off ones first, then new. */
export function Shop({
  list,
  place,
  onAdded,
}: {
  list: readonly Widget[];
  place: WidgetPlace;
  onAdded?: (id: string) => void;
}) {
  const { change, add } = useWidgets.getState();
  const off = list.filter((w) => !w.shown && w.place === place);
  const here = new Set(list.filter((w) => w.place === place).map((w) => w.kind));
  const fresh = KINDS.filter((k) => place === "window" || !here.has(k.id) || k.id === "note" || k.id === "countdown");
  return (
    <div className="w-shop" role="group" aria-label="Добавить виджет" onWheel={sideways}>
      {off.map((w) => (
        <button
          key={w.id}
          type="button"
          title={`Вернуть «${w.title}»`}
          onClick={() => {
            void change(w.id, { shown: true }).catch(() => {});
            onAdded?.(w.id);
          }}
        >
          <img src={widgetArt(w.kind)} alt="" draggable={false} />
          <span>{w.title}</span>
        </button>
      ))}
      {fresh.map((k) => (
        <button
          key={k.id}
          type="button"
          title={k.about}
          onClick={() =>
            void add({ kind: k.id, place })
              .then((w) => onAdded?.(w.id))
              .catch(() => {})
          }
        >
          <img src={widgetArt(k.id)} alt="" draggable={false} />
          <span>{k.label}</span>
        </button>
      ))}
    </div>
  );
}

export function BoardPanel({
  list,
  widget: w,
  look,
  onLook,
  choose,
}: {
  list: readonly Widget[];
  widget?: Widget;
  look: BoardLook;
  onLook: (look: BoardLook) => void;
  choose: (id: string | null) => void;
}) {
  if (!w)
    return (
      <div className="w-panel" key="all">
        <p className="w-panel-hint">
          {look === "hidden"
            ? "Сейчас виджеты скрыты: остров открывается с одной строкой чата."
            : "Нажмите на плитку, чтобы настроить её. Тяните за угол, чтобы изменить размер."}
        </p>
        <Shop list={list} place="island" onAdded={choose} />
        <div className="w-panel-row">
          <span className="w-panel-label">Вид всех плиток</span>
          <Choice label="Вид всех плиток" value={look} options={LOOKS} onChange={onLook} />
        </div>
      </div>
    );
  const change = (p: WidgetPatch) =>
    void useWidgets
      .getState()
      .change(w.id, p)
      .catch(() => {});
  return (
    <div className="w-panel" key={w.id}>
      <div className="w-panel-row">
        <img className="w-panel-art" src={widgetArt(w.kind)} alt="" draggable={false} />
        <span className="w-panel-name">{w.title}</span>
        <Choice label="Размер" value={w.size} options={SIZES} onChange={(size) => change({ size })} />
      </div>
      <div className="w-panel-row">
        {look === "bare" ? (
          <span className="w-panel-hint">Сейчас все виджеты без фона, цвет не виден.</span>
        ) : (
          <Colors kind={w.kind} value={w.color} onChange={(color) => change({ color })} />
        )}
      </div>
      <div className="w-panel-row">
        <button type="button" className="w-chip" onClick={() => choose(null)}>
          <Icon name="plus" size={12} />
          Добавить ещё
        </button>
        <button type="button" className="w-chip" onClick={() => change({ place: "window" })}>
          На рабочий стол
        </button>
        <button type="button" className="w-chip" onClick={() => change({ shown: false })}>
          Убрать
        </button>
        {w.kind === "countdown" && (
          <>
            <span className="w-gap" />
            <CountFields w={w} change={change} />
          </>
        )}
      </div>
    </div>
  );
}
