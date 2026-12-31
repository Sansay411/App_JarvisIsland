// Settings -> «Действия» -> «Сценарии»: the tasks JARVIS was shown once.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import { errorMessage } from "../lib/ipc";
import { tone } from "../lib/tone";
import { hasTauri } from "../lib/workspace-ipc";
import { Icon } from "../ui/Icon";
import { ConfirmButton, Group } from "./controls";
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
    <Group title={tone(vy, "Дела, которые вы показали", "Дела, которые ты показал")}>
      <div className="skills-toolbar">
        <p className="note recipe-lead">
          {tone(
            vy,
            "Сделайте что-нибудь один раз, а Джарвис запомнит кнопки, текст и жесты и повторит сам. Пароли он не записывает.",
            "Сделай что-нибудь один раз, а Джарвис запомнит кнопки, текст и жесты и повторит сам. Пароли он не записывает.",
          )}
        </p>
        <button type="button" className="btn" onClick={() => void call("recipe_record_start", {})}>
          <Icon name="record" size={14} />
          <span>Показать дело</span>
        </button>
      </div>
      {list.length === 0 ? (
        <p className="empty">
          {tone(
            vy,
            "Пока ничего. Скажите «смотри, как я делаю», а в конце «готово».",
            "Пока ничего. Скажи «смотри, как я делаю», а в конце «готово».",
          )}
        </p>
      ) : (
        <ul className="skills-list">
          {list.map((r) => {
            const isOpen = open === r.id;
            return (
              <li key={r.id} className="skill-item">
                <div className="skill-row">
                  <button type="button" className="skill-main" aria-expanded={isOpen} onClick={() => toggle(r)}>
                    <div className="skill-top">
                      <span className="skill-name">{r.name}</span>
                    </div>
                    <div className="skill-desc">{describeRecipe(r)}</div>
                  </button>
                  <div className="skill-controls">
                    <button
                      type="button"
                      className="btn"
                      onClick={() =>
                        void call("agent_send", {
                          text: sayToRun(r),
                          attachments: [],
                          turnId: crypto.randomUUID(),
                          displayText: null,
                        })
                      }
                    >
                      Повторить
                    </button>
                    <ConfirmButton
                      label="Удалить"
                      ariaLabel={`Удалить дело ${r.name}`}
                      onConfirm={() => call("recipe_delete", { id: r.id }, `Дело «${r.name}» удалено`)}
                    />
                  </div>
                </div>
                {isOpen && (
                  <div className="recipe-open">
                    <input
                      value={name}
                      maxLength={80}
                      aria-label="Название дела"
                      onChange={(e) => setName(e.target.value)}
                      onBlur={() => rename(r)}
                      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
                    />
                    {r.last && !r.last.ok && <p className="note">{r.last.note}</p>}
                    <ol className="recipe-steps">
                      {r.steps.map((s, i) => (
                        // The list never changes while it is shown.
                        // biome-ignore lint/suspicious/noArrayIndexKey: steps repeat
                        <li key={i}>{s}</li>
                      ))}
                    </ol>
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </Group>
  );
}
