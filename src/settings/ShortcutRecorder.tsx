// Interactive global shortcut recorder for Settings → Основное.
// Suspends active Jarvis hotkeys while armed, captures modifier + primary key
// via keydown, renders keycaps, and probes OS registration immediately.

import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import { ipc, isTauri } from "../lib/ipc";
import type { ShortcutAction, ShortcutProbeResult, ShortcutProblem, ShortcutSettings } from "../lib/types";
import { captureShortcutEvent, splitKeycaps, validateShortcutLocal } from "./shortcuts";

export interface ShortcutRecorderProps {
  action: ShortcutAction;
  label: string;
  value: string;
  defaultValue: string;
  allShortcuts: ShortcutSettings;
  activeProblem?: ShortcutProblem | null;
  onChange: (next: string) => void;
  onProbe?: (action: ShortcutAction, value: string, all: ShortcutSettings) => Promise<ShortcutProbeResult>;
  inputRef?: React.Ref<HTMLButtonElement>;
}

function detectMac(): boolean {
  if (typeof navigator === "undefined") return false;
  return /mac/i.test(navigator.platform || navigator.userAgent);
}

export function ShortcutRecorder({
  action,
  label,
  value,
  defaultValue,
  allShortcuts,
  activeProblem,
  onChange,
  onProbe,
  inputRef,
}: ShortcutRecorderProps) {
  const [recording, setRecording] = useState(false);
  const [pendingMods, setPendingMods] = useState<string[]>([]);
  const [captureError, setCaptureError] = useState<string | null>(null);
  const [probeResult, setProbeResult] = useState<ShortcutProbeResult | null>(null);
  const [probing, setProbing] = useState(false);

  const pausedRef = useRef(false);
  const probeSeqRef = useRef(0);
  const isMac = detectMac();

  const pauseBackend = useCallback(async () => {
    if (pausedRef.current) return;
    pausedRef.current = true;
    await ipc.shortcuts.pause().catch(() => {});
  }, []);

  const resumeBackend = useCallback(async () => {
    if (!pausedRef.current) return;
    pausedRef.current = false;
    await ipc.shortcuts.resume().catch(() => {});
  }, []);

  const runProbe = useCallback(
    async (candidate: string, nextAll: ShortcutSettings, managePause: boolean) => {
      const seq = ++probeSeqRef.current;
      const local = validateShortcutLocal(action, candidate, nextAll, { isMac });
      if (!local.ok || local.status === "empty") {
        setProbeResult(local.status === "empty" ? null : local);
        setProbing(false);
        return local;
      }

      setProbing(true);
      if (managePause) {
        await pauseBackend();
      }
      try {
        const res = onProbe
          ? await onProbe(action, candidate, nextAll)
          : isTauri()
            ? await ipc.shortcuts.probe(action, candidate, nextAll)
            : local;
        if (probeSeqRef.current === seq) {
          setProbeResult(res);
        }
        return res;
      } catch {
        if (probeSeqRef.current === seq) {
          setProbeResult(local);
        }
        return local;
      } finally {
        if (probeSeqRef.current === seq) {
          setProbing(false);
        }
        if (managePause) {
          await resumeBackend();
        }
      }
    },
    [action, isMac, onProbe, pauseBackend, resumeBackend],
  );

  // Guarantee backend shortcuts resume if the component unmounts or window closes mid-recording.
  useEffect(() => {
    const onUnload = () => {
      if (pausedRef.current) {
        pausedRef.current = false;
        void ipc.shortcuts.resume().catch(() => {});
      }
    };
    window.addEventListener("beforeunload", onUnload);
    return () => {
      window.removeEventListener("beforeunload", onUnload);
      if (pausedRef.current) {
        pausedRef.current = false;
        void ipc.shortcuts.resume().catch(() => {});
      }
    };
  }, []);

  const startRecording = () => {
    if (recording) return;
    setRecording(true);
    setPendingMods([]);
    setCaptureError(null);
    void pauseBackend();
  };

  const stopRecording = (shouldResume = true) => {
    setRecording(false);
    setPendingMods([]);
    if (shouldResume) {
      void resumeBackend();
    }
  };

  const handleKeyDown = (e: ReactKeyboardEvent<HTMLButtonElement>) => {
    if (!recording) {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        startRecording();
      }
      return;
    }

    e.preventDefault();
    e.stopPropagation();

    const outcome = captureShortcutEvent(
      {
        code: e.code,
        key: e.key,
        ctrlKey: e.ctrlKey,
        altKey: e.altKey,
        shiftKey: e.shiftKey,
        metaKey: e.metaKey,
      },
      { isMac },
    );

    if (outcome.kind === "cancel") {
      setCaptureError(null);
      stopRecording(true);
      return;
    }

    if (outcome.kind === "clear") {
      setCaptureError(null);
      setProbeResult(null);
      onChange("");
      stopRecording(true);
      return;
    }

    if (outcome.kind === "modifiers") {
      setPendingMods(outcome.modifiers);
      setCaptureError(null);
      return;
    }

    if (outcome.kind === "error") {
      setCaptureError(outcome.message);
      setPendingMods([]);
      return;
    }

    // Captured a valid shortcut: probe while Jarvis shortcuts are still paused, then resume.
    setCaptureError(null);
    setPendingMods([]);
    setRecording(false);
    const nextAll: ShortcutSettings = { ...allShortcuts, [action]: outcome.shortcut };
    onChange(outcome.shortcut);
    void runProbe(outcome.shortcut, nextAll, false).finally(() => {
      void resumeBackend();
    });
  };

  const handleKeyUp = () => {
    if (recording) {
      setPendingMods([]);
    }
  };

  const handleClear = () => {
    setCaptureError(null);
    setProbeResult(null);
    if (recording) stopRecording(true);
    onChange("");
  };

  const handleReset = () => {
    setCaptureError(null);
    const wasRecording = recording;
    if (wasRecording) {
      setRecording(false);
      setPendingMods([]);
    }
    const nextAll: ShortcutSettings = { ...allShortcuts, [action]: defaultValue };
    onChange(defaultValue);
    void runProbe(defaultValue, nextAll, !wasRecording).finally(() => {
      if (wasRecording) void resumeBackend();
    });
  };

  const keys = splitKeycaps(value);
  const inlineWarning =
    captureError ??
    (probeResult && !probeResult.ok ? probeResult.message : null) ??
    (activeProblem && activeProblem.shortcut === value ? activeProblem.reason : null);
  const inlineOk = !captureError && !probing && probeResult?.ok && probeResult.status === "ok";
  const hasConflict = Boolean(inlineWarning);

  return (
    <div className="shortcut-recorder">
      <div className="shortcut-recorder-row">
        <button
          ref={inputRef}
          type="button"
          className={`shortcut-pad${recording ? " is-recording" : ""}${hasConflict ? " is-error" : ""}${inlineOk ? " is-ok" : ""}`}
          aria-label={`${label}: ${recording ? "идёт запись сочетания" : value || "не назначено"}`}
          aria-pressed={recording}
          onClick={startRecording}
          onKeyDown={handleKeyDown}
          onKeyUp={handleKeyUp}
          onBlur={() => {
            if (recording) {
              setCaptureError(null);
              stopRecording(true);
            }
          }}
        >
          {recording ? (
            <span className="shortcut-recording">
              <span className="shortcut-rec-dot" aria-hidden="true" />
              {pendingMods.length > 0 ? (
                <span className="keycaps" aria-hidden="true">
                  {pendingMods.map((m) => (
                    <kbd key={m}>{m}</kbd>
                  ))}
                  <kbd className="is-pending">…</kbd>
                </span>
              ) : (
                <span className="shortcut-rec-hint">Нажмите сочетание…</span>
              )}
            </span>
          ) : keys.length > 0 ? (
            <span className="keycaps" aria-hidden="true">
              {keys.map((k, i) => (
                <kbd key={`${k}-${i}`}>{k}</kbd>
              ))}
            </span>
          ) : (
            <span className="shortcut-empty">Не назначено</span>
          )}
        </button>

        <button
          type="button"
          className="btn shortcut-action-btn"
          disabled={!value}
          title="Очистить сочетание"
          onClick={handleClear}
        >
          Очистить
        </button>
        <button
          type="button"
          className="btn shortcut-action-btn"
          disabled={value === defaultValue}
          title={`Сбросить на ${defaultValue}`}
          onClick={handleReset}
        >
          Сбросить
        </button>
      </div>

      {recording && !captureError && (
        <div className="shortcut-feedback is-hint">Esc — отмена · Backspace — очистить</div>
      )}
      {probing && <div className="shortcut-feedback is-hint">Проверяю занятость сочетания…</div>}
      {inlineWarning && (
        <div className="shortcut-feedback is-error" role="alert">
          {inlineWarning}
        </div>
      )}
      {inlineOk && (
        <div className="shortcut-feedback is-ok">Свободно · нажмите «Сохранить» внизу</div>
      )}
    </div>
  );
}
