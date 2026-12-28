// «Второй мозг»: the user's notes folder that JARVIS reads and writes
// (src-tauri/src/brain.rs).

import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage } from "../lib/ipc";
import { settingsPlatformCopy } from "../lib/platform";
import { tone } from "../lib/tone";
import { AsyncErrorBanner } from "../ui/AsyncErrorBanner";
import type { SaveMode } from "./autoSave";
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
  onChange: (next: BrainSettings, mode?: SaveMode) => void;
  notify: (tone: Tone, text: string) => void;
  vy: boolean;
}) {
  const [status, setStatus] = useState<BrainStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const reqRef = useRef(0);
  const root = brain.root.trim();
  const platformCopy = settingsPlatformCopy();

  const checkStatus = useCallback((path: string) => {
    const seq = ++reqRef.current;
    setStatusError(null);
    void invoke<BrainStatus>("brain_status", { path })
      .then((next) => {
        if (seq !== reqRef.current) return;
        setStatus(next);
        setStatusError(null);
      })
      .catch((e) => {
        if (seq !== reqRef.current) return;
        setStatus(null);
        setStatusError(errorMessage(e));
      });
  }, []);

  useEffect(() => {
    if (!root || !hasTauri()) {
      reqRef.current += 1;
      setStatus(null);
      setStatusError(null);
      return;
    }
    const t = setTimeout(() => {
      checkStatus(root);
    }, 300);
    return () => {
      clearTimeout(t);
      reqRef.current += 1;
    };
  }, [root, checkStatus]);

  const init = async () => {
    try {
      const made = await invoke<string[]>("brain_init", { path: root });
      notify("ok", made.length ? `Создал: ${made.join(", ")}` : "Структура уже на месте");
      setStatus(await invoke<BrainStatus>("brain_status", { path: root }));
      setStatusError(null);
    } catch (e) {
      notify("error", errorMessage(e));
    }
  };

  return (
    <Group title="Второй мозг">
      <p className="note">
        Папка {tone(vy, "ваших", "твоих")} заметок (например хранилище Obsidian) как память Джарвиса. Он ищет и читает в
        ней ответы о проектах, планах и людях, а итоги пишет в <code>_research/</code>. Правила из{" "}
        <code>AGENTS.md</code> и контекст из <code>_context/index.md</code> он видит в каждом разговоре. Папка{" "}
        <code>_raw/</code> только для чтения. Заметки никуда не отправляются, кроме выбранной модели.
      </p>
      <Row label="Подключить заметки">
        <Switch
          checked={brain.enabled}
          label="Второй мозг"
          onChange={(enabled) => onChange({ ...brain, enabled }, "immediate")}
        />
      </Row>
      <Row label="Папка" hint={platformCopy.brainPathHint}>
        <input
          className="mono"
          value={brain.root}
          spellCheck={false}
          placeholder={platformCopy.brainPathPlaceholder}
          onChange={(e) => onChange({ ...brain, root: e.target.value }, "debounced")}
        />
      </Row>
      {root && statusError && (
        <Row label="Состояние" wide>
          <AsyncErrorBanner
            title="Не удалось проверить папку заметок"
            detail={statusError}
            onRetry={() => checkStatus(root)}
            compact
          />
        </Row>
      )}
      {root && !statusError && status && (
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
