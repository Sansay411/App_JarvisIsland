// Settings -> «Модель»: provider picker, local/custom model dropdown with
// capability metadata, debounced probe card, and optional active check.

import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { errorMessage } from "../lib/ipc";
import { hasTauri } from "../lib/workspace-ipc";
import { Row } from "./controls";
import { isLoopbackEndpoint, type AssistantMode } from "./settingsMode";
import {
  buildProbeBadges,
  isLocalOrCustomPreset,
  type ModelOption,
  type ModelProbe,
  type ModelsListResult,
} from "./modelProbe";

/** Gemini chat models that call tools well (checked 2026-11-30). */
const GEMINI_MODELS = ["gemini-3.1-flash-lite", "gemini-3.5-flash", "gemini-3.8-flash", "gemini-3.1-pro-preview"];

export interface ProviderPreset {
  id: string;
  label: string;
  baseUrl: string;
  defaultModel: string;
  needsKey: boolean;
  dashscope: boolean;
}

export interface ProviderDraft {
  mode?: AssistantMode;
  preset: string;
  baseUrl: string;
  model: string;
  visionModel: string;
  temperature: number;
  fallbacks?: FallbackModel[];
}

export interface FallbackModel {
  preset: string;
  model: string;
}

/** Presets a backup can use without asking for another key. */
const BACKUP_PRESETS = ["jarvis-cloud", "gemini", "ollama", "lmstudio"];

function FallbackRows({
  provider,
  presets,
  onChange,
}: {
  provider: ProviderDraft;
  presets: ProviderPreset[];
  onChange: (next: FallbackModel[]) => void;
}) {
  const list = provider.fallbacks ?? [];
  const options = presets.filter((p) => BACKUP_PRESETS.includes(p.id) || p.id === provider.preset);
  const rows = [...list.slice(0, 2), ...(list.length < 2 ? [{ preset: "", model: "" }] : [])];
  const update = (i: number, patch: Partial<FallbackModel>) => {
    const next = rows.map((r, j) => (j === i ? { ...r, ...patch } : r)).filter((r) => r.preset);
    onChange(next);
  };
  return (
    <>
      {rows.map((row, i) => {
        const p = presets.find((x) => x.id === row.preset);
        return (
          <Row
            key={i}
            label={i === 0 ? "Запасная модель" : "Вторая запасная"}
            hint={
              i === 0
                ? "Если основная модель упёрлась в лимит, ключ не подошёл или провайдер недоступен, шаг продолжит запасная."
                : undefined
            }
            group
          >
            {({ hintId }) => (
              <div className="inline">
                <select
                  aria-label={i === 0 ? "Провайдер запасной модели" : "Провайдер второй запасной модели"}
                  aria-describedby={hintId}
                  value={row.preset}
                  style={{ maxWidth: 190 }}
                  onChange={(e) => {
                    const np = presets.find((x) => x.id === e.target.value);
                    update(i, { preset: e.target.value, model: np?.defaultModel ?? "" });
                  }}
                >
                  <option value="">Нет</option>
                  {options.map((o) => (
                    <option key={o.id} value={o.id}>
                      {o.label}
                    </option>
                  ))}
                </select>
                {row.preset && row.preset !== "jarvis-cloud" && (
                  <input
                    aria-label={i === 0 ? "Название запасной модели" : "Название второй запасной модели"}
                    aria-describedby={hintId}
                    className="mono"
                    style={{ minWidth: 170, flex: 1 }}
                    value={row.model}
                    placeholder={p?.defaultModel || "модель"}
                    spellCheck={false}
                    list={row.preset === "gemini" ? "gemini-models" : undefined}
                    onChange={(e) => update(i, { model: e.target.value })}
                  />
                )}
              </div>
            )}
          </Row>
        );
      })}
    </>
  );
}

export interface ModelSectionQaMock {
  models?: ModelsListResult | null;
  probe?: ModelProbe | null;
  probeError?: string | null;
}

interface OfflineProfile {
  base: string;
  target: string;
  label: string;
  size: string;
  hardware: string;
  desc: string;
  recommended?: boolean;
}

const OFFLINE_PROFILES: OfflineProfile[] = [
  {
    base: "qwen3.5:2b",
    target: "jarvis-qwen3.5:2b",
    label: "Qwen 3.5 · 2B",
    size: "2,7–3,1 ГБ",
    hardware: "лучше от 16 ГБ ОЗУ, работает и на 8 ГБ",
    desc: "Лучший баланс: разговор, память и инструменты заметно надёжнее.",
    recommended: true,
  },
  {
    base: "qwen3.5:0.8b",
    target: "jarvis-qwen3.5:0.8b",
    label: "Qwen 3.5 · 0,8B",
    size: "1,2–1,3 ГБ",
    hardware: "комфортно от 8 ГБ ОЗУ; на 4 ГБ только впритык",
    desc: "Самая лёгкая и быстрая, но чаще ошибается в сложных просьбах.",
  },
];

interface OllamaPullEvent {
  model: string;
  status: string;
  done: number;
  total: number;
  state: "downloading" | "done" | "cancelled" | "error";
  error: string | null;
}

function formatGb(bytes: number): string {
  if (!bytes) return "…";
  return `${(bytes / 1_000_000_000).toFixed(1).replace(".", ",")} ГБ`;
}

function localizedPullStatus(status: string): string {
  if (/[А-Яа-яЁё]/.test(status)) return status;
  const s = status.toLowerCase();
  if (s.includes("pulling manifest")) return "Проверяю модель…";
  if (s.startsWith("downloading")) return "Скачиваю модель…";
  if (s.includes("verifying")) return "Проверяю файлы…";
  if (s.includes("writing manifest")) return "Завершаю установку…";
  if (s.includes("removing")) return "Очищаю лишние файлы…";
  if (s.includes("using existing")) return "Проверяю уже скачанные файлы…";
  if (s.includes("success")) return "Готово";
  return "Скачиваю модель…";
}

function isOllamaConnectionError(message: string): boolean {
  const lower = message.toLowerCase();
  return (
    lower.includes("нет соединения") ||
    lower.includes("error sending request") ||
    lower.includes("connection refused") ||
    lower.includes("failed to connect") ||
    lower.includes("tcp connect") ||
    lower.includes("client error (connect)") ||
    lower.includes("os error 61") ||
    lower.includes("os error 111")
  );
}

function localizedOllamaError(message: string): string {
  const lower = message.toLowerCase();
  if (message.startsWith("Модель скачалась, но не запустилась")) {
    return "Модель скачалась, но не запустилась на этом компьютере. Попробуйте более лёгкий профиль или обновите Ollama.";
  }
  if (lower.includes("no space") || lower.includes("not enough space") || lower.includes("disk full")) {
    return "Не хватает места на диске для модели. Освободите место и попробуйте ещё раз.";
  }
  if (lower.includes("file does not exist") || lower.includes("pull model manifest") || lower.includes("model not found")) {
    return "Модель не найдена в каталоге Ollama. Обновите Ollama и попробуйте ещё раз.";
  }
  if (isOllamaConnectionError(message)) {
    return "Не удалось подключиться к Ollama. Установите и запустите её, затем попробуйте ещё раз.";
  }
  if (lower.includes("timed out") || lower.includes("timeout") || lower.includes("не ответила")) {
    return "Ollama не ответила вовремя. Проверьте, запущена ли она, и попробуйте ещё раз.";
  }
  if (lower.includes("permission denied") || lower.includes("access is denied")) {
    return "Ollama не смогла записать файлы модели. Проверьте права доступа к её папке.";
  }
  if (/^[А-Яа-яЁё]/.test(message) && !/[a-z]{3,}/i.test(message)) return message;
  return "Не удалось скачать или запустить модель. Попробуйте ещё раз или выберите более лёгкий профиль.";
}

function modelFilter(models: ModelOption[], query: string, showAll: boolean): ModelOption[] {
  const q = query.trim().toLowerCase();
  if (showAll || !q) return models;
  const filtered = models.filter((m) => m.id.toLowerCase().includes(q));
  return filtered.length > 0 ? filtered : models;
}

function ModelCombobox({
  id,
  ariaDescribedBy,
  value,
  placeholder,
  models,
  loading,
  onChange,
  onRefresh,
}: {
  id?: string;
  ariaDescribedBy?: string;
  value: string;
  placeholder: string;
  models: ModelOption[];
  loading: boolean;
  onChange: (next: string) => void;
  onRefresh: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [showAll, setShowAll] = useState(true);
  const [activeIdx, setActiveIdx] = useState(-1);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) {
      setActiveIdx(-1);
      return;
    }
    const onDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [open]);

  const visible = useMemo(() => modelFilter(models, value, showAll), [models, value, showAll]);

  useEffect(() => {
    setActiveIdx((i) => (i >= visible.length ? Math.max(-1, visible.length - 1) : i));
  }, [visible.length]);

  return (
    <div className="model-combo" ref={wrapRef}>
      <div className="inline">
        <input
          id={id}
          aria-describedby={ariaDescribedBy}
          className="mono"
          value={value}
          placeholder={placeholder}
          spellCheck={false}
          aria-expanded={open}
          aria-autocomplete="list"
          onFocus={() => {
            if (models.length > 0) {
              setShowAll(true);
              setOpen(true);
            }
          }}
          onChange={(e) => {
            onChange(e.target.value);
            setShowAll(false);
            setActiveIdx(-1);
            if (models.length > 0) setOpen(true);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              setOpen(false);
              return;
            }
            if (visible.length === 0) return;
            if (e.key === "ArrowDown") {
              e.preventDefault();
              if (!open) setOpen(true);
              setActiveIdx((i) => (i + 1) % visible.length);
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              if (!open) setOpen(true);
              setActiveIdx((i) => (i <= 0 ? visible.length - 1 : i - 1));
            } else if (e.key === "Enter" && open && activeIdx >= 0 && activeIdx < visible.length) {
              e.preventDefault();
              const picked = visible[activeIdx];
              if (picked) {
                onChange(picked.id);
                setOpen(false);
              }
            }
          }}
        />
        {models.length > 0 && (
          <button
            type="button"
            className="btn model-list-btn"
            title="Выбрать из списка моделей сервера"
            aria-label="Список моделей"
            onClick={() => {
              setShowAll(true);
              setOpen((o) => !o);
            }}
          >
            <span>{models.length}</span>
            <span className={`model-caret${open ? " is-open" : ""}`} aria-hidden="true" />
          </button>
        )}
        <button
          type="button"
          className="btn"
          disabled={loading}
          title="Обновить список моделей с сервера"
          onClick={onRefresh}
        >
          {loading ? "…" : "Обновить"}
        </button>
      </div>

      {open && visible.length > 0 && (
        <ul className="model-menu" role="listbox" aria-label="Модели на сервере">
          {visible.map((m, idx) => {
            const selected = m.id === value;
            const active = idx === activeIdx || (activeIdx < 0 && selected);
            const note = m.reason ?? (m.vision === "yes" ? "видит экран" : undefined);
            return (
              <li key={m.id} role="option" aria-selected={selected}>
                <button
                  type="button"
                  className={`model-opt${active ? " is-active" : ""}${!m.suitable ? " is-unsuitable" : ""}`}
                  title={m.reason ?? undefined}
                  onMouseEnter={() => setActiveIdx(idx)}
                  onClick={() => {
                    onChange(m.id);
                    setOpen(false);
                  }}
                >
                  <span className="model-opt-id mono">{m.id}</span>
                  {note && (
                    <span className={`model-opt-tag${!m.suitable ? " is-bad" : m.vision === "yes" ? " is-vision" : ""}`}>
                      {note}
                    </span>
                  )}
                </button>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

export function ModelSection({
  provider,
  presets,
  preset,
  hasLlmKey,
  llmKeyMatchesOrigin,
  busy,
  onPatchProvider,
  onTest,
  onUseOfflineModel,
  renderKeyField,
  qaMock,
}: {
  provider: ProviderDraft;
  presets: ProviderPreset[];
  preset: ProviderPreset;
  hasLlmKey: boolean;
  llmKeyMatchesOrigin?: boolean;
  busy: boolean;
  onPatchProvider: (patch: Partial<ProviderDraft>) => void;
  onTest: () => void;
  onUseOfflineModel?: (model: string) => void;
  renderKeyField: (baseUrl: string) => ReactNode;
  qaMock?: ModelSectionQaMock | null;
}) {
  const isLocal = isLocalOrCustomPreset(preset.id);
  const effectiveUrl = (provider.baseUrl.trim() || preset.baseUrl).replace(/\/+$/, "");
  const invalidLocalEndpoint = provider.mode === "local" && !isLoopbackEndpoint(effectiveUrl);
  const cloud = provider.mode === "cloud";

  const [modelsList, setModelsList] = useState<ModelsListResult | null>(qaMock?.models ?? null);
  const [modelsLoading, setModelsLoading] = useState(false);
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [pull, setPull] = useState<OllamaPullEvent | null>(null);
  const modelsSeq = useRef(0);

  const [probe, setProbe] = useState<ModelProbe | null>(qaMock?.probe ?? null);
  const [probeLoading, setProbeLoading] = useState(false);
  const [activeLoading, setActiveLoading] = useState(false);
  const [probeError, setProbeError] = useState<string | null>(qaMock?.probeError ?? null);
  const probeSeq = useRef(0);

  useEffect(() => {
    if (!qaMock) return;
    if (qaMock.models !== undefined) setModelsList(qaMock.models);
    if (qaMock.probe !== undefined) setProbe(qaMock.probe);
    if (qaMock.probeError !== undefined) setProbeError(qaMock.probeError);
  }, [qaMock]);

  const fetchModels = useCallback(async () => {
    if (!isLocal || !effectiveUrl || invalidLocalEndpoint) {
      setModelsList(null);
      setModelsError(null);
      return;
    }
    if (!hasTauri()) return;
    const seq = ++modelsSeq.current;
    setModelsLoading(true);
    setModelsError(null);
    try {
      const res = await invoke<ModelsListResult>("models_list", {
        preset: preset.id,
        baseUrl: effectiveUrl,
      });
      if (modelsSeq.current !== seq) return;
      setModelsList(res);
    } catch (e) {
      if (modelsSeq.current !== seq) return;
      setModelsList(null);
      setModelsError(errorMessage(e));
    } finally {
      if (modelsSeq.current === seq) setModelsLoading(false);
    }
  }, [isLocal, effectiveUrl, invalidLocalEndpoint, preset.id]);

  const runProbe = useCallback(
    async (opts?: { active?: boolean; refresh?: boolean }) => {
      const model = provider.model.trim();
      if (!isLocal || !effectiveUrl || invalidLocalEndpoint || !model) {
        setProbe(null);
        setProbeError(null);
        return;
      }
      if (!hasTauri()) return;
      const seq = ++probeSeq.current;
      const isActive = !!opts?.active;
      if (isActive) setActiveLoading(true);
      else setProbeLoading(true);
      setProbeError(null);
      try {
        const res = await invoke<ModelProbe>("model_probe", {
          preset: preset.id,
          baseUrl: effectiveUrl,
          model,
          active: isActive,
          refresh: !!opts?.refresh,
        });
        if (probeSeq.current === seq) {
          setProbe(res);
        }
      } catch (e) {
        if (probeSeq.current === seq) {
          setProbe(null);
          setProbeError(errorMessage(e));
        }
      } finally {
        if (probeSeq.current === seq) {
          setProbeLoading(false);
          setActiveLoading(false);
        }
      }
    },
    [isLocal, effectiveUrl, invalidLocalEndpoint, preset.id, provider.model],
  );

  const selectOfflineModel = useCallback(
    (model: string) => {
      if (onUseOfflineModel) onUseOfflineModel(model);
      else onPatchProvider({ preset: "ollama", baseUrl: "", model });
    },
    [onPatchProvider, onUseOfflineModel],
  );

  useEffect(() => {
    if (!hasTauri()) return;
    const off = listen<OllamaPullEvent>("ollama:pull", (event) => {
      const next = event.payload;
      setPull(next);
      if (next.state === "done") {
        selectOfflineModel(next.model);
        void fetchModels();
      }
    });
    return () => {
      void off.then((f) => f());
    };
  }, [fetchModels, selectOfflineModel]);

  useEffect(() => {
    if (!pull || (pull.state !== "done" && pull.state !== "cancelled")) return;
    const timer = window.setTimeout(() => setPull(null), 2800);
    return () => window.clearTimeout(timer);
  }, [pull]);

  const startOfflineDownload = useCallback(
    async (profile: OfflineProfile) => {
      if (!hasTauri() || invalidLocalEndpoint) return;
      setPull({ model: profile.target, status: "Подключаюсь…", done: 0, total: 0, state: "downloading", error: null });
      try {
        const prepared = await invoke<string>("ollama_prepare", {
          baseUrl: effectiveUrl,
          model: profile.base,
          target: profile.target,
          numCtx: 16_384,
        });
        // Events normally select the model already; this is the race-safe path
        // if the final event arrived before the listener finished attaching.
        selectOfflineModel(prepared);
        void fetchModels();
      } catch (e) {
        const message = errorMessage(e);
        if (!message.toLowerCase().includes("отмен")) {
          setPull({ model: profile.target, status: "Ошибка", done: 0, total: 0, state: "error", error: message });
        }
      }
    },
    [effectiveUrl, fetchModels, invalidLocalEndpoint, selectOfflineModel],
  );

  const cancelOfflineDownload = useCallback(() => {
    if (hasTauri()) void invoke("ollama_pull_cancel").catch(() => {});
  }, []);

  // Fetch installed models when switching to a local/custom preset or changing URL.
  useEffect(() => {
    if (!isLocal || !effectiveUrl) {
      setModelsList(null);
      return;
    }
    if (qaMock) return;
    const t = window.setTimeout(() => void fetchModels(), 250);
    return () => window.clearTimeout(t);
  }, [isLocal, effectiveUrl, fetchModels, qaMock]);

  // Automatically probe the selected model (debounced) for local/custom presets.
  useEffect(() => {
    if (!isLocal || !effectiveUrl || !provider.model.trim()) {
      setProbe(null);
      setProbeError(null);
      return;
    }
    if (qaMock) return;
    const t = window.setTimeout(() => void runProbe(), 450);
    return () => window.clearTimeout(t);
  }, [isLocal, effectiveUrl, provider.model, runProbe, qaMock]);

  const badges = useMemo(() => (probe ? buildProbeBadges(probe, provider.visionModel) : []), [probe, provider.visionModel]);
  const visionModels = useMemo(
    () => (modelsList?.models ?? []).filter((m) => m.vision === "yes" && m.id !== provider.model),
    [modelsList, provider.model],
  );
  const showVisionFieldOutside = isLocal && (probe?.vision === "no" || provider.visionModel.trim().length > 0);
  const showActiveButton =
    probe?.vision === "unknown" || probe?.tools === "unknown" || (!!probeError && preset.id === "custom");
  const installedModelIds = useMemo(() => new Set((modelsList?.models ?? []).map((m) => m.id)), [modelsList]);
  const pullActive = pull?.state === "downloading";
  const pullMessage = pull
    ? pull.state === "error"
      ? localizedOllamaError(pull.error ?? "")
      : localizedPullStatus(pull.status)
    : null;
  const showOllamaHelp =
    !modelsLoading && (modelsError !== null || (pull?.state === "error" && isOllamaConnectionError(pull.error ?? "")));

  const offlineCard = preset.id === "ollama" && (
    <section className="offline-card" aria-label="Готовые модели Ollama">
      <div className="offline-head">
        <div>
          <h3>Готовые модели Ollama</h3>
          <p>
            Выберите модель по объёму памяти компьютера. После первого скачивания она работает без сети.
          </p>
        </div>
      </div>

      <div className="offline-grid">
        {OFFLINE_PROFILES.map((profile) => {
          const installed = installedModelIds.has(profile.target);
          const active = provider.model === profile.target;
          const thisPull = pullActive && pull?.model === profile.target;
          return (
            <div key={profile.target} className={`offline-choice${active ? " is-active" : ""}`}>
              <div className="offline-choice-head">
                <strong>{profile.label}</strong>
                {profile.recommended && <span className="offline-badge">рекомендую</span>}
              </div>
              <div className="offline-meta">
                {profile.size} · {profile.hardware}
              </div>
              <p>{profile.desc}</p>
              <div className="offline-actions">
                {active ? (
                  <span className="ok-text">Выбрана</span>
                ) : installed ? (
                  <button type="button" className="btn btn-primary" disabled={pullActive} onClick={() => selectOfflineModel(profile.target)}>
                    Использовать
                  </button>
                ) : (
                  <button type="button" className="btn btn-primary" disabled={pullActive || invalidLocalEndpoint || !hasTauri()} onClick={() => void startOfflineDownload(profile)}>
                    {thisPull ? "Скачиваю…" : installedModelIds.has(profile.base) ? "Настроить" : "Скачать"}
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>

      {pull && (
        <div className={`offline-progress${pull.state === "error" ? " is-error" : ""}`} role="status">
          <div className="offline-progress-top">
            <span>{pullMessage}</span>
            {pullActive && pull.total > 0 && (
              <span className="mono">
                {formatGb(pull.done)} / {formatGb(pull.total)}
              </span>
            )}
          </div>
          {pullActive && pull.total > 0 && (
            <div className="meter" aria-hidden="true">
              <i style={{ width: `${Math.min(100, Math.round((pull.done / pull.total) * 100))}%` }} />
            </div>
          )}
          {pullActive ? (
            <button type="button" className="btn" onClick={cancelOfflineDownload}>
              Отменить
            </button>
          ) : pull.state === "error" ? (
            <button type="button" className="btn" onClick={() => setPull(null)}>
              Скрыть
            </button>
          ) : null}
        </div>
      )}

      {showOllamaHelp && (
        <p className="offline-warning">
          Ollama не отвечает.{" "}
          <button type="button" className="btn" onClick={() => void invoke("ollama_open_download").catch(() => {})}>
            Скачать Ollama
          </button>{" "}
          <button type="button" className="btn" onClick={() => void fetchModels()}>
            Проверить снова
          </button>{" "}
          Установите и запустите её, затем проверьте подключение ещё раз.
        </p>
      )}
      <p className="offline-note">
        Модель и голосовой пакет скачиваются один раз. Облачное распознавание при выборе офлайн-модели отключается
        автоматически.
      </p>
    </section>
  );

  const apiUrlRow = (
    <Row
      label="Адрес API"
      hint={preset.baseUrl ? `Пусто — ${preset.baseUrl}` : "Укажите адрес OpenAI-совместимого API (например http://localhost:1234/v1)."}
    >
      {({ id, hintId }) => (
        <input
          id={id}
          aria-describedby={hintId}
          className="mono"
          value={provider.baseUrl}
          placeholder={preset.baseUrl || "http://localhost:8080/v1"}
          spellCheck={false}
          onChange={(e) => onPatchProvider({ baseUrl: e.target.value })}
        />
      )}
    </Row>
  );

  const modelInputRow = (
    <Row
      label="Модель"
      hint={
        preset.id === "jarvis-cloud"
          ? "DeepSeek V4.1 Flash через Jarvis Cloud: без ключа, с дневным лимитом на устройство."
          : preset.id === "deepseek"
            ? "V4.1 Flash: быстрые ответы, понимание экрана и поиск в интернете."
            : preset.id === "gemini"
              ? "gemini-3.1-flash-lite: ответ за ~1 с. gemini-3.5-flash и gemini-3.8-flash: умнее, но дольше."
            : preset.dashscope
              ? "qwen3.8-flash: быстрее, qwen3.8-max: сильнее."
              : preset.id === "ollama"
                ? "Установленные модели подгружаются из Ollama автоматически."
                : preset.id === "lmstudio"
                  ? "Список моделей берётся из локального сервера LM Studio."
                  : "Название модели на сервере (можно выбрать из списка или ввести вручную)."
      }
    >
      {({ id, hintId }) =>
        isLocal ? (
          <>
            <ModelCombobox
              id={id}
              ariaDescribedBy={hintId}
              value={provider.model}
              placeholder="Выберите или введите модель"
              models={modelsList?.models ?? []}
              loading={modelsLoading}
              onChange={(m) => onPatchProvider({ model: m })}
              onRefresh={() => void fetchModels()}
            />
            {modelsError && (
              <p className="probe-key-hint" style={{ color: "var(--err, #b42318)" }}>
                {modelsError}
              </p>
            )}
          </>
        ) : (
          <>
            <input
              id={id}
              aria-describedby={hintId}
              className="mono"
              value={provider.model}
              spellCheck={false}
              list={preset.id === "gemini" ? "gemini-models" : undefined}
              onChange={(e) => onPatchProvider({ model: e.target.value })}
            />
          </>
        )
      }
    </Row>
  );

  const visionModelRow = (
    <Row label="Модель для экрана" hint="Для скриншотов и картинок. Пусто — используется основная модель.">
      {({ id, hintId }) => (
        <div className="vision-field">
          <input
            id={id}
            aria-describedby={hintId}
            className="mono"
            value={provider.visionModel}
            placeholder="Например qwen2.5vl:7b"
            spellCheck={false}
            onChange={(e) => onPatchProvider({ visionModel: e.target.value })}
          />
          {visionModels.length > 0 && (
            <div className="vision-chips">
              {visionModels.slice(0, 4).map((m) => (
                <button
                  key={m.id}
                  type="button"
                  className={`vision-chip${provider.visionModel === m.id ? " is-on" : ""}`}
                  onClick={() => onPatchProvider({ visionModel: m.id })}
                >
                  {m.id}
                </button>
              ))}
            </div>
          )}
        </div>
      )}
    </Row>
  );

  return (
    <div className="group">
      <h2>Модель для ответов</h2>
      <div className="group-rows">
        {cloud ? <Row label="DeepSeek Flash" hint="Работает через Jarvis Cloud. Ключ не нужен."><span>Jarvis Cloud</span></Row> : <Row label={provider.mode === "local" ? "Сервер на компьютере" : "Провайдер"}>
          {({ id }) => (
            <select
              id={id}
              value={provider.preset}
              onChange={(e) => {
                const p = presets.find((x) => x.id === e.target.value)!;
                const keepModel = p.defaultModel || (p.id === provider.preset ? provider.model : "");
                onPatchProvider({
                  preset: p.id,
                  baseUrl: "",
                  model: keepModel,
                });
              }}
            >
              {presets.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.label}
                </option>
              ))}
            </select>
          )}
        </Row>}

        {invalidLocalEndpoint && <p className="error-text">Укажите адрес на этом компьютере, например http://localhost:11434/v1.</p>}

        {offlineCard}

        {isLocal && preset.id === "custom" && apiUrlRow}

        {preset.id === "auto" && renderKeyField(effectiveUrl)}
        {preset.needsKey && (
          <>
            {renderKeyField(effectiveUrl)}
            {preset.id === "custom" && !hasLlmKey && (
              <p className="probe-key-hint">Для локальных адресов (localhost) ключ не обязателен.</p>
            )}
            {hasLlmKey && llmKeyMatchesOrigin === false && preset.id !== "custom" && preset.id !== "gemini" && (
              <p className="probe-key-hint">
                Сохранённый ключ относится к другому провайдеру. Нажмите «Заменить», чтобы указать ключ для {preset.label}.
              </p>
            )}
          </>
        )}

        {(isLocal || preset.defaultModel === "" || preset.id === "gemini") && modelInputRow}

        {isLocal && provider.model.trim() && (
          <div className={`probe-card${probe ? ` is-${probe.verdict}` : ""}`} role="region" aria-label="Проверка локальной модели">
            {probeLoading && !probe ? (
              <div className="probe-head">
                <span className="probe-status">
                  <span className="probe-dot is-loading" />
                  <span>Проверяю возможности модели…</span>
                </span>
              </div>
            ) : probeError ? (
              <div className="probe-head">
                <span className="probe-status is-error">{probeError}</span>
                <div className="probe-actions">
                  {showActiveButton && (
                    <button
                      type="button"
                      className="btn"
                      disabled={activeLoading}
                      onClick={() => void runProbe({ active: true, refresh: true })}
                    >
                      {activeLoading ? "Проверяю на деле…" : "Проверить на деле"}
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn"
                    disabled={probeLoading}
                    onClick={() => void runProbe({ refresh: true })}
                  >
                    Повторить
                  </button>
                </div>
              </div>
            ) : probe ? (
              <>
                <div className="probe-head">
                  <span className="probe-status">
                    <span className={`probe-dot is-${probe.verdict}`} aria-hidden="true" />
                    <span>{probe.summary}</span>
                  </span>
                  <div className="probe-actions">
                    {showActiveButton && (
                      <button
                        type="button"
                        className="btn btn-primary"
                        disabled={activeLoading || probeLoading}
                        onClick={() => void runProbe({ active: true, refresh: true })}
                      >
                        {activeLoading ? "Проверяю на деле…" : "Проверить на деле"}
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn"
                      disabled={probeLoading || activeLoading}
                      onClick={() => void runProbe({ refresh: true })}
                    >
                      {probeLoading ? "…" : "Перепроверить"}
                    </button>
                  </div>
                </div>

                <div className="probe-badges">
                  {badges.map((b) => (
                    <span key={b.id} className={`probe-badge is-${b.status}`}>
                      <span className="probe-glyph" aria-hidden="true">
                        {b.glyph}
                      </span>
                      <span>{b.label}</span>
                      {b.sub && <span className="probe-badge-sub mono">{b.sub}</span>}
                    </span>
                  ))}
                </div>

                {probe.notes.length > 0 && (
                  <details className="probe-fixes" open={probe.verdict !== "ok"}>
                    <summary>
                      {probe.verdict === "ok" ? `Подробности (${probe.notes.length})` : `Как исправить (${probe.notes.length})`}
                    </summary>
                    <ul>
                      {probe.notes.map((n, i) => (
                        <li key={i}>{n}</li>
                      ))}
                    </ul>
                  </details>
                )}
              </>
            ) : null}
          </div>
        )}

        {showVisionFieldOutside && visionModelRow}

        {!cloud && preset.id !== "auto" && (!isLocal || preset.id !== "custom" || !showVisionFieldOutside) && (
          <details className="more">
            <summary>{isLocal ? "Дополнительные настройки сервера" : "Адрес API и модель для экрана"}</summary>
            {(!isLocal || preset.id !== "custom") && apiUrlRow}
            {!isLocal && preset.defaultModel !== "" && preset.id !== "gemini" && modelInputRow}
            {!showVisionFieldOutside && visionModelRow}
          </details>
        )}

        {preset.id === "auto" ? (
          <p className="probe-key-hint">Gemini 3.1 Flash Lite отвечает на текст и изображения. Если Gemini недоступен, используется Jarvis Cloud.</p>
        ) : !cloud && provider.mode !== "local" ? (
          <FallbackRows provider={provider} presets={presets} onChange={(fallbacks) => onPatchProvider({ fallbacks })} />
        ) : null}
        <datalist id="gemini-models">
          {GEMINI_MODELS.map((m) => (
            <option key={m} value={m} />
          ))}
        </datalist>

        <Row label="Проверить подключение" hint="Короткий запрос к модели с текущими настройками.">
          <button className="btn" disabled={busy || invalidLocalEndpoint || !hasTauri()} onClick={onTest}>
            {busy ? "Проверяю…" : "Проверить"}
          </button>
        </Row>
      </div>
    </div>
  );
}
