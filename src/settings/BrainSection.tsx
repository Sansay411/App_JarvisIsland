// «Второй мозг»: the user's notes folder that JARVIS reads and writes
// (src-tauri/src/brain.rs).

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errorMessage } from "../lib/ipc";
import { Group, Row, Switch } from "./controls";

export type BrainSettings = { enabled: boolean; root: string };

type BrainStatus = { ok: boolean; notes: number; hasRules: boolean; hasContext: boolean; problem: string | null };

type Tone = "ok" | "error" | "info";

const hasTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export function BrainSection({
  brain,
  onChange,
  notify,
  vy,
}: {
  brain: BrainSettings;
  onChange: (next: BrainSettings) => void;
  notify: (tone: Tone, text: string) => void;
  vy: boolean;
}) {
  const [status, setStatus] = useState<BrainStatus | null>(null);
  const root = brain.root.trim();

  useEffect(() => {
    if (!root || !hasTauri()) {
      setStatus(null);
      return;
    }
    const t = setTimeout(() => {
      void invoke<BrainStatus>("brain_status", { path: root })
        .then(setStatus)
        .catch(() => setStatus(null));
    }, 300);
    return () => clearTimeout(t);
  }, [root]);

  const init = async () => {
    try {
      const made = await invoke<string[]>("brain_init", { path: root });
      notify("ok", made.length ? `Создал: ${made.join(", ")}` : "Структура уже на месте");
      setStatus(await invoke<BrainStatus>("brain_status", { path: root }));
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  return (
    <Group title="Второй мозг">
      <p className="note">
        Папка {vy ? "ваших" : "твоих"} заметок (например хранилище Obsidian) как память Джарвиса. Он ищет и читает в ней ответы о проектах, планах и людях, а итоги пишет в <code>_research/</code>. Правила из <code>AGENTS.md</code> и контекст из <code>_context/index.md</code> он видит в каждом разговоре. Папка <code>_raw/</code> только для чтения. Заметки никуда не отправляются, кроме выбранной модели.
      </p>
      <Row label="Подключить заметки">
        <Switch checked={brain.enabled} label="Второй мозг" onChange={(enabled) => onChange({ ...brain, enabled })} />
      </Row>
      <Row label="Папка" hint="Полный путь, например C:\Users\me\Documents\Obsidian\Мозг">
        {({ id, hintId }) => (
          <input
            id={id}
            aria-describedby={hintId}
            className="mono"
            value={brain.root}
            spellCheck={false}
            placeholder="C:\…\Заметки"
            onChange={(e) => onChange({ ...brain, root: e.target.value })}
          />
        )}
      </Row>
      {root && status && (
        <Row label="Состояние">
          {status.ok ? (
            <div className="inline">
              <span className="ok-text">
                Заметок: {status.notes}
                {status.hasRules ? " · есть AGENTS.md" : ""}
                {status.hasContext ? " · есть _context" : ""}
              </span>
              {(!status.hasRules || !status.hasContext) && (
                <button type="button" className="btn" onClick={() => void init()}>
                  Создать структуру
                </button>
              )}
            </div>
          ) : (
            <div className="inline">
              <span className="error-text">{status.problem}</span>
              <button type="button" className="btn" onClick={() => void init()}>
                Создать папку
              </button>
            </div>
          )}
        </Row>
      )}
    </Group>
  );
}
