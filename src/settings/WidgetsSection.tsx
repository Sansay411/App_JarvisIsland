// Settings -> «Действия» -> «Виджеты»: the board of the island itself, arranged
// right here, then the widgets on the desktop, then the ones taken off. Pages
// JARVIS writes are made in the chat: here they are only arranged, given the
// internet or deleted.

import { type ReactNode, useEffect, useState } from "react";
import { errorMessage } from "../lib/ipc";
import { tone } from "../lib/tone";
import { startWidgetsFeed, useWidgets } from "../store/widgets";
import { widgetArt } from "../widgets/art";
import { Board } from "../widgets/Board";
import { Colors, Shop } from "../widgets/BoardPanel";
import { startFeeds } from "../widgets/feeds";
import {
  type BoardLook,
  countdownOf,
  onIsland,
  SIZES,
  type Widget,
  type WidgetKind,
  type WidgetPatch,
  type WidgetPlace,
} from "../widgets/model";
import { ConfirmButton, Row, Segmented, Switch } from "./controls";
import "../widgets/widgets.css";

type Notify = (tone: "ok" | "error" | "info", text: string) => void;

const PLACES: { id: WidgetPlace; label: string }[] = [
  { id: "island", label: "В острове" },
  { id: "window", label: "На рабочем столе" },
];

const whereIs = (w: Widget) =>
  [SIZES.find((s) => s.id === w.size)?.name, w.onTop && "поверх окон", w.locked && "закреплён"]
    .filter(Boolean)
    .join(", ");

/** Keeps what is typed until the field is left. */
function Typed({ id, value, onDone }: { id: string; value: string; onDone: (v: string) => void }) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const done = () => {
    if (text.trim() && text !== value) onDone(text.trim());
    else setText(value);
  };
  return (
    <input
      id={id}
      value={text}
      maxLength={60}
      onChange={(e) => setText(e.target.value)}
      onBlur={done}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
    />
  );
}

function Editor({
  w,
  change,
  remove,
  close,
}: {
  w: Widget;
  change: (p: WidgetPatch) => void;
  remove: () => Promise<void>;
  close: () => void;
}) {
  const count = w.kind === "countdown" ? countdownOf(w.config, new Date()) : null;
  const rows: ReactNode[] = [];
  if (count) {
    rows.push(
      <Row key="date" label="До какой даты">
        {({ id }) => (
          <input
            id={id}
            type="datetime-local"
            value={count.date.length === 10 ? `${count.date}T00:00` : count.date.slice(0, 16)}
            onChange={(e) => e.target.value && change({ config: { ...count, date: e.target.value } })}
          />
        )}
      </Row>,
      <Row key="label" label="Подпись">
        {({ id }) => <Typed id={id} value={count.label} onDone={(label) => change({ config: { ...count, label } })} />}
      </Row>,
    );
  }
  return (
    <li className="scene-editor">
      <Row label="Название">{({ id }) => <Typed id={id} value={w.title} onDone={(title) => change({ title })} />}</Row>
      <Row label="Где">
        <Segmented label="Где" value={w.place} options={PLACES} onChange={(place) => change({ place })} />
      </Row>
      <Row label="Размер" hint="Окно можно растянуть и за любой край.">
        <Segmented
          label="Размер"
          value={w.size}
          options={SIZES.map((s) => ({ id: s.id, label: s.name }))}
          onChange={(size) => change({ size })}
        />
      </Row>
      <Row label="Цвет">
        <Colors kind={w.kind} value={w.color} onChange={(color) => change({ color })} />
      </Row>
      <Row label="Закрепить на месте" hint="Окно нельзя случайно сдвинуть или растянуть.">
        <Switch label="Закрепить на месте" checked={w.locked} onChange={(locked) => change({ locked })} />
      </Row>
      <Row label="Поверх всех окон" hint="Иначе лежит на рабочем столе, под окнами.">
        <Switch label="Поверх всех окон" checked={w.onTop} onChange={(onTop) => change({ onTop })} />
      </Row>
      {rows}
      {w.hosts.length > 0 && (
        <Row label="Интернет" hint={`Только эти сайты: ${w.hosts.join(", ")}.`}>
          <Switch label="Интернет" checked={w.net} onChange={(net) => change({ net })} />
        </Row>
      )}
      <div className="scene-foot">
        <ConfirmButton label="Удалить" onConfirm={remove} />
        <span className="scene-gap" />
        <button type="button" className="btn btn-primary" onClick={close}>
          Готово
        </button>
      </div>
    </li>
  );
}

export function WidgetsSection({
  notify,
  vy,
  look,
  onLook,
}: {
  notify: Notify;
  vy: boolean;
  look: BoardLook;
  onLook: (look: BoardLook) => void;
}) {
  const list = useWidgets((s) => s.list);
  const { change, remove } = useWidgets.getState();
  const [open, setOpen] = useState<string | null>(null);
  const kinds = [...new Set(onIsland(list).map((w) => w.kind))].sort().join(" ");

  useEffect(() => {
    void startWidgetsFeed().catch((e) => notify("error", errorMessage(e)));
  }, [notify]);
  useEffect(() => {
    void startFeeds(kinds.split(" ") as WidgetKind[]);
  }, [kinds]);

  const patch = (id: string) => (p: WidgetPatch) => {
    change(id, p).catch((e) => notify("error", errorMessage(e)));
  };
  const drop = (w: Widget) => async () => {
    try {
      await remove(w.id);
      setOpen(null);
      notify("ok", `Виджет «${w.title}» удалён`);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };
  const desk = list.filter((w) => w.shown && w.place === "window");
  const away = list.filter((w) => !w.shown);

  return (
    <>
      <section className="group" aria-label="В острове">
        <h2 className="is-over-cards">В острове</h2>
        <div className="board-stage">
          <Board fixed look={look} onLook={onLook} />
        </div>
        <p className="group-note">
          Это остров, каким он откроется. Здесь его можно настроить так же, как по кнопке «Изменить» в нём самом.
        </p>
      </section>

      <section className="group" aria-label="На рабочем столе">
        <h2 className="is-over-cards">На рабочем столе</h2>
        {desk.length > 0 && (
          <ul className="scenes">
            {desk.map((w) =>
              open === w.id ? (
                <Editor key={w.id} w={w} change={patch(w.id)} close={() => setOpen(null)} remove={drop(w)} />
              ) : (
                <li key={w.id} className="scene">
                  <img className="scene-art" src={widgetArt(w.kind)} alt="" draggable={false} />
                  <button type="button" className="scene-open" title="Настроить" onClick={() => setOpen(w.id)}>
                    <span className="scene-name">{w.title}</span>
                  </button>
                  <span className="scene-about">{whereIs(w)}</span>
                  <button type="button" className="scene-run" onClick={() => patch(w.id)({ shown: false })}>
                    Убрать
                  </button>
                </li>
              ),
            )}
          </ul>
        )}
        <div className="wset-add">
          <h3>{desk.length > 0 ? "Добавить ещё" : tone(vy, "Выберите, что поставить", "Выбери, что поставить")}</h3>
          <Shop list={list} place="window" onAdded={setOpen} />
        </div>
        <p className="group-note">
          Окно виджета двигают за любое место и растягивают за край. Рядом с краем экрана и с другими виджетами оно
          выравнивается само. Правая кнопка открывает меню.
        </p>
        <p className="group-note">
          Нужен другой виджет? {tone(vy, "Попросите", "Попроси")} Джарвиса: «Сделай виджет с курсом доллара».
        </p>
      </section>

      {away.length > 0 && (
        <section className="group" aria-label="Убранные">
          <h2 className="is-over-cards">Убранные</h2>
          <ul className="cards2">
            {away.map((w) => (
              <li key={w.id} className="card2">
                <img className="idea-art" src={widgetArt(w.kind)} alt="" draggable={false} />
                <span className="card2-words">
                  <span className="card2-name">{w.title}</span>
                  <span className="card2-about">
                    {w.place === "island" ? "Стоял в острове" : "Стоял на рабочем столе"}
                  </span>
                </span>
                <span className="wset-take">
                  <button type="button" className="btn" onClick={() => patch(w.id)({ shown: true })}>
                    Вернуть
                  </button>
                  <ConfirmButton label="Удалить" onConfirm={drop(w)} />
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
