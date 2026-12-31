// Settings -> «Действия» -> «Сценарии»: the user's scenarios as cards with a
// picture. A press on the card opens it for editing in its place, «Запустить»
// starts it. Below are ideas that are added with one press.

import { useEffect, useState } from "react";
import { errorMessage } from "../lib/ipc";
import { tone } from "../lib/tone";
import { type RoutineItem, useWorkspaceRoutines } from "../lib/workspace-ipc";
import { Icon } from "../ui/Icon";
import { RadioGroup, RadioItem } from "../ui/RadioGroup";
import { ConfirmButton, Row, Switch } from "./controls";
import { type Idea, ideasLeft, PICTURES, pictureOf } from "./scenes";

type Notify = (tone: "ok" | "error" | "info", text: string) => void;
type Draft = Idea & { id: string | null };

const EMPTY: Draft = { id: null, title: "", subtitle: "", icon: "bolt", prompt: "", autonomy: true };

function Editor({ initial, onClose, notify }: { initial: Draft; onClose: () => void; notify: Notify }) {
  const save = useWorkspaceRoutines((s) => s.save);
  const remove = useWorkspaceRoutines((s) => s.remove);
  const [d, setD] = useState<Draft>({ ...initial, icon: pictureOf(initial.icon).id });
  const [busy, setBusy] = useState(false);
  const patch = (p: Partial<Draft>) => setD((x) => ({ ...x, ...p }));
  const filled = d.title.trim() && d.prompt.trim();

  const store = async () => {
    setBusy(true);
    try {
      await save({ ...d, title: d.title.trim(), subtitle: d.subtitle.trim(), prompt: d.prompt.trim() });
      notify("ok", "Сценарий сохранён");
      onClose();
    } catch (e) {
      notify("error", errorMessage(e));
      setBusy(false);
    }
  };

  const drop = async (id: string) => {
    try {
      await remove(id);
      notify("ok", `Сценарий «${initial.title}» удалён`);
      onClose();
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  return (
    <li className="scene-editor">
      <RadioGroup
        className="scene-pictures"
        label="Картинка сценария"
        value={d.icon}
        options={PICTURES.map((p) => p.id as string)}
        onChange={(icon) => patch({ icon })}
      >
        {PICTURES.map((p) => (
          <RadioItem
            key={p.id}
            value={p.id as string}
            className={`scene-picture${d.icon === p.id ? " is-on" : ""}`}
            aria-label={p.label}
          >
            <img src={p.src} alt="" draggable={false} />
          </RadioItem>
        ))}
      </RadioGroup>
      <Row label="Название">
        {({ id }) => (
          <input
            id={id}
            // biome-ignore lint/a11y/noAutofocus: the editor opens on the user's press
            autoFocus={initial.id === null}
            value={d.title}
            maxLength={60}
            placeholder="Например, Перед созвоном"
            onChange={(e) => patch({ title: e.target.value })}
          />
        )}
      </Row>
      <Row label="Подпись" hint="Одна строка на карточке.">
        {({ id, hintId }) => (
          <input
            id={id}
            aria-describedby={hintId}
            value={d.subtitle}
            maxLength={120}
            onChange={(e) => patch({ subtitle: e.target.value })}
          />
        )}
      </Row>
      <Row label="Что сделать" hint="Обычными словами, по шагам.">
        {({ id, hintId }) => (
          <textarea
            id={id}
            aria-describedby={hintId}
            rows={5}
            value={d.prompt}
            placeholder="Сверни лишние окна, поставь громкость 20% и включи фокус на 45 минут"
            onChange={(e) => patch({ prompt: e.target.value })}
          />
        )}
      </Row>
      <Row label="Без лишних вопросов" hint="Окна, звук и таймеры меняются сразу. Важное всё равно спросит.">
        <Switch label="Без лишних вопросов" checked={d.autonomy} onChange={(autonomy) => patch({ autonomy })} />
      </Row>
      <div className="scene-foot">
        {initial.id && <ConfirmButton label="Удалить" onConfirm={() => drop(initial.id!)} />}
        <span className="scene-gap" />
        <button type="button" className="btn" disabled={busy} onClick={onClose}>
          Отмена
        </button>
        <button type="button" className="btn btn-primary" disabled={busy || !filled} onClick={() => void store()}>
          {busy ? "Сохраняю…" : "Сохранить"}
        </button>
      </div>
    </li>
  );
}

export function ScenesSection({ notify, vy }: { notify: Notify; vy: boolean }) {
  const routines = useWorkspaceRoutines((s) => s.routines);
  const load = useWorkspaceRoutines((s) => s.load);
  const save = useWorkspaceRoutines((s) => s.save);
  const run = useWorkspaceRoutines((s) => s.run);
  /** The id being edited, or «new». */
  const [open, setOpen] = useState<string | null>(null);

  useEffect(() => {
    void load();
  }, [load]);

  const start = async (r: RoutineItem) => {
    try {
      await run(r.id);
      notify("ok", `Запущен сценарий «${r.title}»`);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };
  const take = async (idea: Idea) => {
    try {
      await save(idea);
      notify("ok", `Сценарий «${idea.title}» добавлен`);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  const ideas = ideasLeft(routines);
  const close = () => setOpen(null);
  return (
    <>
      <section className="group" aria-label="Мои сценарии">
        <h2 className="is-over-cards">Мои сценарии</h2>
        <ul className="scenes">
          {routines.map((r) =>
            open === r.id ? (
              <Editor key={r.id} initial={r} onClose={close} notify={notify} />
            ) : (
              <li key={r.id} className="scene">
                <img className="scene-art" src={pictureOf(r.icon).src} alt="" draggable={false} />
                <button type="button" className="scene-open" title="Изменить" onClick={() => setOpen(r.id)}>
                  <span className="scene-name">{r.title}</span>
                </button>
                <span className="scene-about">{r.subtitle}</span>
                <button
                  type="button"
                  className="scene-run"
                  aria-label={`Запустить «${r.title}»`}
                  onClick={() => void start(r)}
                >
                  <Icon name="play" size={12} />
                  Запустить
                </button>
              </li>
            ),
          )}
          {open === "new" ? (
            <Editor initial={EMPTY} onClose={close} notify={notify} />
          ) : (
            <li className="scene is-new">
              <span className="scene-plus" aria-hidden="true">
                <Icon name="plus" size={22} />
              </span>
              <button type="button" className="scene-open" onClick={() => setOpen("new")}>
                <span className="scene-name">Свой сценарий</span>
              </button>
              <span className="scene-about">{tone(vy, "Опишите", "Опиши")} словами, что делать</span>
            </li>
          )}
        </ul>
        <p className="group-note">В чате сценарий запускается через «/» и его название.</p>
      </section>

      {ideas.length > 0 && (
        <section className="group" aria-label="Идеи">
          <h2 className="is-over-cards">Идеи</h2>
          <ul className="cards2">
            {ideas.map((i) => (
              <li key={i.title} className="card2">
                <img className="idea-art" src={pictureOf(i.icon).src} alt="" draggable={false} />
                <span className="card2-words">
                  <span className="card2-name">{i.title}</span>
                  <span className="card2-about">{i.subtitle}</span>
                </span>
                <button
                  type="button"
                  className="round-btn"
                  aria-label={`Добавить «${i.title}»`}
                  title="Добавить"
                  onClick={() => void take(i)}
                >
                  <Icon name="plus" size={16} />
                </button>
              </li>
            ))}
          </ul>
        </section>
      )}
    </>
  );
}
