// Settings -> «Действия» -> «Сценарии»: the tasks JARVIS was shown once.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { errorMessage } from "../lib/ipc";
import { tone } from "../lib/tone";
import { hasTauri } from "../lib/workspace-ipc";
import { Icon } from "../ui/Icon";
import show from "./art/show.webp";
import { ConfirmButton } from "./controls";
import { describeRecipe, type RecipeSummary, SAMPLE_RECIPES, sayToRun } from "./recipesModel";

interface Props {
  notify: (tone: "ok" | "error" | "info", text: string) => void;
  vy: boolean;
}

export function RecipesSection({ notify, vy }: Props) {
  const [list, setList] = useState<RecipeSummary[] | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [name, setName] = useState("");

  const refresh = useCallback(() => {
    if (!hasTauri()) {
      setList((prev) => prev ?? SAMPLE_RECIPES);
      return;
    }
    void invoke<RecipeSummary[]>("recipes_list")
      .then(setList)
      .catch((e) => {
        notify("error", errorMessage(e));
        setList([]);
      });
  }, [notify]);

  useEffect(() => {
    refresh();
    if (!hasTauri()) return;
    const un = listen("recipes:changed", refresh);
    return () => void un.then((f) => f());
  }, [refresh]);

  const call = async (command: string, args: Record<string, unknown>, done?: string) => {
    if (!hasTauri()) return;
    try {
      await invoke(command, args);
      if (done) notify("ok", done);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  const toggle = (r: RecipeSummary) => {
    setOpen(open === r.id ? null : r.id);
    setName(r.name);
  };

  const rename = (r: RecipeSummary) => {
    const to = name.trim();
    if (to && to !== r.name) void call("recipe_rename", { id: r.id, name: to }, `Теперь это «${to}»`);
    else setName(r.name);
  };

  if (list === null) return null;
  return (
    <section className="group" aria-label={tone(vy, "Дела, которые вы показали", "Дела, которые ты показал")}>
      <h2 className="is-over-cards">{tone(vy, "Дела, которые вы показали", "Дела, которые ты показал")}</h2>
      <div className="show-once">
        <img src={show} alt="" draggable={false} />
        <div>
          <strong>{tone(vy, "Покажите один раз, дальше он сам", "Покажи один раз, дальше он сам")}</strong>
          <p>
            {tone(
              vy,
              "Джарвис запомнит кнопки, текст и жесты. Пароли он не записывает. Голосом: «смотри, как я делаю», а в конце «готово».",
              "Джарвис запомнит кнопки, текст и жесты. Пароли он не записывает. Голосом: «смотри, как я делаю», а в конце «готово».",
            )}
          </p>
        </div>
        <button type="button" className="btn btn-primary" onClick={() => void call("recipe_record_start", {})}>
          Показать дело
        </button>
      </div>
      {list.length > 0 && (
        <ul className="cards2 is-after">
          {list.map((r) => {
            const isOpen = open === r.id;
            const failed = r.last && !r.last.ok;
            return (
              <li key={r.id} className={`card2${isOpen ? " is-open" : ""}`}>
                <span className="card2-words">
                  <button type="button" className="card2-open" aria-expanded={isOpen} onClick={() => toggle(r)}>
                    <span className="card2-name">{r.name}</span>
                  </button>
                  <span className="card2-about">{describeRecipe(r)}</span>
                </span>
                <button
                  type="button"
                  className="round-btn"
                  aria-label={`Повторить «${r.name}»`}
                  title="Повторить"
                  onClick={() =>
                    void call("agent_send", {
                      text: sayToRun(r),
                      attachments: [],
                      turnId: crypto.randomUUID(),
                      displayText: null,
                    })
                  }
                >
                  <Icon name="play" size={14} />
                </button>
                {isOpen && (
                  <div className="recipe-open">
                    {failed && <p className="callout">{r.last!.note}</p>}
                    <ol className="recipe-steps">
                      {r.steps.map((s, i) => (
                        // The list never changes while it is shown.
                        // biome-ignore lint/suspicious/noArrayIndexKey: steps repeat
                        <li key={i}>{s}</li>
                      ))}
                    </ol>
                    <div className="scene-foot">
                      <input
                        value={name}
                        maxLength={80}
                        aria-label="Название дела"
                        onChange={(e) => setName(e.target.value)}
                        onBlur={() => rename(r)}
                        onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                      />
                      <span className="scene-gap" />
                      <ConfirmButton
                        label="Удалить"
                        ariaLabel={`Удалить дело ${r.name}`}
                        onConfirm={() => call("recipe_delete", { id: r.id }, `Дело «${r.name}» удалено`)}
                      />
                    </div>
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
