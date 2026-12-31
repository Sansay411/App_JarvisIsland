// Settings → MCP: servers that lend JARVIS their tools. Changes apply at once
// (there is no save bar here). Env values and headers are written to the OS
// key store; this page only ever sees their names.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useId, useState } from "react";
import { errorMessage } from "../lib/ipc";
import { settingsPlatformCopy } from "../lib/platform";
import { tone } from "../lib/tone";
import { useAsyncData } from "../lib/useAsyncData";
import { hasTauri } from "../lib/workspace-ipc";
import { AsyncErrorBanner } from "../ui/AsyncErrorBanner";
import { Icon } from "../ui/Icon";
import { ServiceMark } from "../ui/ServiceMark";
import { ConfirmButton, Group, Row, Segmented, Switch } from "./controls";
import { build, CATALOG, CATEGORIES, type CatalogCategory, type CatalogEntry, NEEDS_LABEL, ready } from "./mcpCatalog";

type Transport = { type: "stdio"; command: string; args: string[]; cwd: string } | { type: "http"; url: string };

interface ServerConfig {
  id: string;
  name: string;
  enabled: boolean;
  transport: Transport;
  envKeys: string[];
  headerKeys: string[];
  disabledTools: string[];
}

interface ToolView {
  name: string;
  title: string;
  description: string;
  risk: "low" | "moderate" | "high";
  enabled: boolean;
}

interface ServerView {
  config: ServerConfig;
  state: "off" | "idle" | "connecting" | "running" | "failed";
  error: string | null;
  serverInfo: string;
  tools: ToolView[];
}

type Tone = "ok" | "error" | "info";

const STATE_LABEL: Record<ServerView["state"], string> = {
  off: "Выключен",
  idle: "Наготове",
  connecting: "Подключаюсь…",
  running: "Работает",
  failed: "Не подключился",
};

const RISK_LABEL: Record<ToolView["risk"], string> = {
  low: "только чтение",
  moderate: "спрошу один раз",
  high: "спрошу каждый раз",
};

interface Draft {
  previousId: string | null;
  name: string;
  kind: "stdio" | "http";
  command: string;
  args: string;
  cwd: string;
  url: string;
  /** New secret values; `null` keeps what is stored. */
  secrets: string | null;
  storedKeys: string[];
  enabled: boolean;
  disabledTools: string[];
  note?: string;
}

const emptyDraft = (): Draft => ({
  previousId: null,
  name: "",
  kind: "stdio",
  command: "npx",
  args: "",
  cwd: "",
  url: "",
  secrets: "",
  storedKeys: [],
  enabled: true,
  disabledTools: [],
});

function draftOf(s: ServerView): Draft {
  const t = s.config.transport;
  const keys = t.type === "stdio" ? s.config.envKeys : s.config.headerKeys;
  return {
    previousId: s.config.id,
    name: s.config.name,
    kind: t.type,
    command: t.type === "stdio" ? t.command : "npx",
    args: t.type === "stdio" ? t.args.join("\n") : "",
    cwd: t.type === "stdio" ? t.cwd : "",
    url: t.type === "http" ? t.url : "",
    secrets: keys.length > 0 ? null : "",
    storedKeys: keys,
    enabled: s.config.enabled,
    disabledTools: s.config.disabledTools,
  };
}

/** «KEY=value» (env) or «Name: value» (headers), one per line. */
function parseSecrets(text: string, kind: Draft["kind"]): Record<string, string> {
  const out: Record<string, string> = {};
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    const at = kind === "stdio" ? line.indexOf("=") : line.indexOf(":");
    if (at <= 0)
      throw new Error(
        kind === "stdio"
          ? `Строка «${line}»: нужен формат ИМЯ=значение`
          : `Строка «${line}»: нужен формат Имя: значение`,
      );
    const value = line.slice(at + 1).trim();
    if (value) out[line.slice(0, at).trim()] = value;
  }
  return out;
}

function sameOrigin(a: string, b: string): boolean {
  try {
    return new URL(a).origin === new URL(b).origin;
  } catch {
    return false;
  }
}

/** The catalog entry a server came from: its logo, also when it was added by hand. */
function markOf(c: ServerConfig): string {
  const name = c.name.trim().toLowerCase();
  const known = CATALOG.find((e) => e.id === c.id || e.name.toLowerCase() === name || (e.aliases ?? []).includes(name));
  return known?.id ?? c.id;
}

/** «12 инструментов», or «9 из 12». */
function toolsLine(all: number, on: number): string {
  if (on !== all) return `инструментов: ${on} из ${all}`;
  const d = all % 10;
  const h = all % 100;
  const word =
    d === 1 && h !== 11 ? "инструмент" : d >= 2 && d <= 4 && (h < 12 || h > 14) ? "инструмента" : "инструментов";
  return `${all} ${word}`;
}

/** Shown in the browser, where there is no app to ask. */
const sample = (id: string, name: string, state: ServerView["state"], tools: string[]): ServerView => ({
  config: {
    id,
    name,
    enabled: state !== "off",
    transport: { type: "http", url: `https://${id}.example/mcp` },
    envKeys: [],
    headerKeys: [],
    disabledTools: [],
  },
  state,
  error: state === "failed" ? "Ключ не подошёл" : null,
  serverInfo: "",
  tools: tools.map((title) => ({ name: title, title, description: "", risk: "low", enabled: true })),
});
const SAMPLE_SERVERS: ServerView[] = [
  sample("github", "GitHub", "running", ["Поиск по коду", "Задачи", "Запросы на слияние"]),
  sample("notion", "Notion", "idle", ["Поиск", "Страница"]),
  sample("home-assistant", "Home Assistant", "failed", []),
];

function where(t: Transport): string {
  return t.type === "stdio" ? [t.command, ...t.args].join(" ") : t.url;
}

function ServerForm({
  initial,
  onDone,
  notify,
  vy,
}: {
  initial: Draft;
  onDone: () => void;
  notify: (tone: Tone, text: string) => void;
  vy: boolean;
}) {
  const [d, setD] = useState(initial);
  const [saving, setSaving] = useState(false);
  const platformCopy = settingsPlatformCopy();
  const patch = (p: Partial<Draft>) => setD((x) => ({ ...x, ...p }));

  const save = async () => {
    try {
      const values = d.secrets === null ? null : parseSecrets(d.secrets, d.kind);
      const transport: Transport =
        d.kind === "stdio"
          ? {
              type: "stdio",
              command: d.command.trim(),
              args: d.args
                .split("\n")
                .map((a) => a.trim())
                .filter(Boolean),
              cwd: d.cwd.trim(),
            }
          : { type: "http", url: d.url.trim() };
      const config: ServerConfig = {
        id: d.previousId ?? "",
        name: d.name,
        enabled: d.enabled,
        transport,
        envKeys: [],
        headerKeys: [],
        disabledTools: d.disabledTools,
      };
      const secrets =
        values === null ? null : d.kind === "stdio" ? { env: values, headers: {} } : { env: {}, headers: values };
      setSaving(true);
      notify("info", d.enabled ? "Запускаю сервер и читаю его инструменты…" : "Сохраняю…");
      await invoke("mcp_save", { config, secrets, previousId: d.previousId });
      if (d.enabled && hasTauri()) {
        const latest = await invoke<ServerView[]>("mcp_list").catch(() => [] as ServerView[]);
        const savedId =
          d.previousId ||
          d.name
            .trim()
            .toLowerCase()
            .replace(/[^a-z0-9_-]+/g, "-");
        const matched = latest.find((s) => s.config.id === savedId || s.config.name === d.name);
        if (matched && matched.state === "failed") {
          notify("error", matched.error ? `${d.name}: ${matched.error}` : `${d.name}: не удалось запустить сервер`);
          onDone();
          return;
        }
      }
      notify("ok", "Сервер сохранён");
      onDone();
    } catch (e) {
      notify("error", e instanceof Error ? e.message : errorMessage(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="mcp-form">
      {d.note && <p className="note">{d.note}</p>}
      <Row label="Название">
        {({ id }) => (
          <input
            id={id}
            value={d.name}
            placeholder="Например, GitHub"
            onChange={(e) => patch({ name: e.target.value })}
          />
        )}
      </Row>
      <Row
        label="Где работает"
        hint="Локальный сервер — программа на этом компьютере. Удалённый — веб-адрес сервера в сети."
      >
        <Segmented
          label="mcp-kind"
          value={d.kind}
          options={[
            { id: "stdio", label: "Локальный" },
            { id: "http", label: "Удалённый" },
          ]}
          onChange={(kind) => patch({ kind, secrets: d.secrets ?? "" })}
        />
      </Row>
      {d.kind === "stdio" ? (
        <>
          <Row label="Команда" hint="npx, uvx, docker или полный путь к программе.">
            {({ id, hintId }) => (
              <input
                id={id}
                aria-describedby={hintId}
                className="mono"
                value={d.command}
                spellCheck={false}
                onChange={(e) => patch({ command: e.target.value })}
              />
            )}
          </Row>
          <Row
            label="Аргументы"
            hint={`По одному на строку — пути с пробелами так не ломаются. Переменные вида ${platformCopy.envVarExample} раскрываются.`}
          >
            <textarea
              className="mono"
              rows={3}
              value={d.args}
              spellCheck={false}
              onChange={(e) => patch({ args: e.target.value })}
            />
          </Row>
          <Row label="Рабочая папка" hint="Необязательно. По умолчанию — папка пользователя.">
            {({ id, hintId }) => (
              <input
                id={id}
                aria-describedby={hintId}
                className="mono"
                value={d.cwd}
                spellCheck={false}
                onChange={(e) => patch({ cwd: e.target.value })}
              />
            )}
          </Row>
        </>
      ) : (
        <Row label="Адрес">
          {({ id }) => (
            <input
              id={id}
              className="mono"
              value={d.url}
              spellCheck={false}
              placeholder="https://…/mcp"
              // Saved headers stay with the address they were entered for.
              onChange={(e) =>
                patch({
                  url: e.target.value,
                  ...(d.secrets === null && !sameOrigin(initial.url, e.target.value) ? { secrets: "" } : {}),
                })
              }
            />
          )}
        </Row>
      )}
      <Row
        label={d.kind === "stdio" ? "Переменные окружения" : "Заголовки"}
        hint={`${d.kind === "stdio" ? "ИМЯ=значение" : "Имя: значение"}, по одной на строку. Хранятся в ${platformCopy.keyStoreLocation}.`}
        group={d.secrets === null}
      >
        {d.secrets === null ? (
          <div className="inline">
            <span className="ok-text">Сохранены: {d.storedKeys.join(", ")}</span>
            <button className="btn" onClick={() => patch({ secrets: "" })}>
              Заменить
            </button>
          </div>
        ) : (
          <div className="row-control-stack">
            <textarea
              className="mono"
              rows={2}
              value={d.secrets}
              spellCheck={false}
              autoComplete="off"
              placeholder={d.kind === "stdio" ? "GITHUB_TOKEN=…" : "Authorization: Bearer …"}
              onChange={(e) => patch({ secrets: e.target.value })}
            />
            {d.kind === "http" && d.storedKeys.length > 0 && !sameOrigin(initial.url, d.url) && (
              <span className="note">
                Адрес изменился, поэтому сохранённые заголовки не переносятся. {tone(vy, "Введите", "Введи")} их заново.
              </span>
            )}
          </div>
        )}
      </Row>
      <div className="actions mcp-form-actions">
        <button className="btn" disabled={saving} onClick={onDone}>
          Отмена
        </button>
        <button className="btn btn-primary" disabled={saving || !d.name.trim()} onClick={() => void save()}>
          {saving ? "Подключаюсь…" : "Сохранить"}
        </button>
      </div>
    </div>
  );
}

function ImportForm({
  onDone,
  notify,
  vy,
}: {
  onDone: () => void;
  notify: (tone: Tone, text: string) => void;
  vy: boolean;
}) {
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const noteId = useId();
  const platformCopy = settingsPlatformCopy();
  const run = async () => {
    setBusy(true);
    notify("info", "Добавляю серверы и читаю их инструменты…");
    try {
      const names = await invoke<string[]>("mcp_import", { text });
      notify("ok", `Добавлено: ${names.join(", ")}`);
      onDone();
    } catch (e) {
      notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="mcp-form">
      <p className="note" id={noteId}>
        {tone(vy, "Вставьте", "Вставь")} конфигурацию из Claude Desktop, Cursor или VS Code — объект «mcpServers»
        целиком. Переменные окружения и заголовки уйдут в {platformCopy.keyStoreLocation}.
      </p>
      <textarea
        className="mono mcp-import"
        rows={8}
        value={text}
        spellCheck={false}
        aria-label="Конфигурация MCP-серверов в формате JSON"
        aria-describedby={noteId}
        placeholder={'{\n  "mcpServers": {\n    "time": { "command": "uvx", "args": ["mcp-server-time"] }\n  }\n}'}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="actions mcp-form-actions">
        <button className="btn" disabled={busy} onClick={onDone}>
          Отмена
        </button>
        <button className="btn btn-primary" disabled={busy || !text.trim()} onClick={() => void run()}>
          {busy ? "Подключаюсь…" : "Добавить"}
        </button>
      </div>
    </div>
  );
}

/** What it takes to connect: «без ключа, нужен Node.js». */
function needsLine(e: CatalogEntry): string {
  const has = (...targets: string[]) => e.fields.some((f) => !f.optional && targets.includes(f.target));
  const access = has("env", "header")
    ? "нужен ключ"
    : has("url")
      ? "нужен адрес"
      : has("arg")
        ? "нужна папка"
        : "без ключа";
  return [access, e.needs && NEEDS_LABEL[e.needs]].filter(Boolean).join(", ");
}

function CatalogCard({
  entry,
  installed,
  notify,
  onDone,
}: {
  entry: CatalogEntry;
  installed: boolean;
  notify: (tone: Tone, text: string) => void;
  onDone: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const platformCopy = settingsPlatformCopy();
  const [values, setValues] = useState<Record<string, string>>(() =>
    Object.fromEntries(entry.fields.map((f) => [f.key, f.initial ?? ""])),
  );

  const connect = async () => {
    setBusy(true);
    notify("info", `${entry.name}: запускаю и читаю инструменты…`);
    try {
      const { transport, secrets } = build(entry, values);
      const config: ServerConfig = {
        id: entry.id,
        name: entry.name,
        enabled: true,
        transport,
        envKeys: [],
        headerKeys: [],
        disabledTools: [],
      };
      await invoke("mcp_save", { config, secrets, previousId: null });
      if (hasTauri()) {
        const latest = await invoke<ServerView[]>("mcp_list").catch(() => [] as ServerView[]);
        const matched = latest.find((s) => s.config.id === entry.id);
        if (matched && matched.state === "failed") {
          notify("error", matched.error ? `${entry.name}: ${matched.error}` : `${entry.name}: не удалось подключиться`);
          onDone();
          return;
        }
      }
      notify("ok", `${entry.name} подключён`);
      setOpen(false);
      onDone();
    } catch (e) {
      notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <li className={`card2${open && !installed ? " is-open" : ""}`}>
      <ServiceMark id={entry.id} />
      <span className="card2-words">
        <span className="card2-name">{entry.name}</span>
        <span className="card2-about" title={entry.description}>
          {entry.description}
        </span>
        <span className="card2-needs">{needsLine(entry)}</span>
      </span>
      {installed ? (
        <span className="round-btn is-done" role="img" aria-label="Подключён" title="Подключён">
          <Icon name="check" size={16} />
        </span>
      ) : (
        <button
          type="button"
          className={`round-btn${busy ? " is-busy" : ""}`}
          disabled={busy}
          aria-expanded={entry.fields.length > 0 ? open : undefined}
          aria-label={open ? `Свернуть ${entry.name}` : `Подключить ${entry.name}`}
          title={open ? "Свернуть" : "Подключить"}
          onClick={() => (entry.fields.length === 0 ? void connect() : setOpen((v) => !v))}
        >
          <Icon name={busy ? "sync" : open ? "close" : "plus"} size={16} />
        </button>
      )}
      {open && !installed && (
        <div className="mcp-cat-form">
          {entry.note && <p className="note">{entry.note}</p>}
          {entry.fields.map((f) => (
            <Row key={f.key} label={f.label} hint={f.hint}>
              {({ id, hintId }) => (
                <div className="mcp-cat-field">
                  <input
                    id={id}
                    aria-describedby={hintId}
                    className="mono"
                    type={f.target === "env" || f.target === "header" ? "password" : "text"}
                    autoComplete="off"
                    spellCheck={false}
                    value={values[f.key] ?? ""}
                    placeholder={f.placeholder}
                    onChange={(e) => setValues((v) => ({ ...v, [f.key]: e.target.value }))}
                  />
                  {f.link && (
                    <a
                      className="mcp-cat-link"
                      href={f.link}
                      target="_blank"
                      rel="noreferrer"
                      onClick={(e) => {
                        if (hasTauri() && f.link) {
                          e.preventDefault();
                          void invoke("open_url", { url: f.link }).catch((err) => notify("error", errorMessage(err)));
                        }
                      }}
                    >
                      Где взять
                    </a>
                  )}
                </div>
              )}
            </Row>
          ))}
          <div className="actions mcp-form-actions">
            <button className="btn" disabled={busy} onClick={() => setOpen(false)}>
              Отмена
            </button>
            <button className="btn btn-primary" disabled={busy || !ready(entry, values)} onClick={() => void connect()}>
              {busy ? "Подключаю…" : "Подключить"}
            </button>
          </div>
          {entry.fields.some((f) => f.target === "env" || f.target === "header") && (
            <p className="note">Ключи хранятся в {platformCopy.keyStoreLocation} и уходят только этому серверу.</p>
          )}
        </div>
      )}
    </li>
  );
}

function Catalog({
  servers,
  notify,
  onDone,
}: {
  servers: ServerView[];
  notify: (tone: Tone, text: string) => void;
  onDone: () => void;
}) {
  const [cat, setCat] = useState<CatalogCategory | "all">("all");
  const [query, setQuery] = useState("");
  const q = query.trim().toLowerCase();
  const have = new Set(servers.map((s) => s.config.id));
  const list = CATALOG.filter(
    (e) =>
      (cat === "all" || e.category === cat) &&
      (!q || `${e.name} ${(e.aliases ?? []).join(" ")} ${e.description}`.toLowerCase().includes(q)),
  );
  // Everything at once is read by subject, a chosen subject or a search is one list.
  const parts =
    cat === "all" && !q
      ? CATEGORIES.filter((c) => c.id !== "all").map((c) => ({
          title: c.label,
          list: list.filter((e) => e.category === c.id),
        }))
      : [{ title: "", list }];
  return (
    <div className="mcp-catalog">
      <div className="mcp-cat-find">
        <Icon name="search" size={15} />
        <input
          aria-label="Поиск серверов в каталоге MCP"
          value={query}
          placeholder="Почта, поиск, GitHub, умный дом…"
          onChange={(e) => setQuery(e.target.value)}
        />
      </div>
      <div className="mcp-cat-chips" role="tablist">
        {CATEGORIES.map((c) => (
          <button
            key={c.id}
            type="button"
            role="tab"
            aria-selected={cat === c.id}
            className={`mcp-cat-chip${cat === c.id ? " is-on" : ""}`}
            onClick={() => setCat(c.id)}
          >
            {c.label}
          </button>
        ))}
      </div>
      {list.length === 0 ? (
        <p className="empty">Ничего не нашлось. Любой другой сервер можно добавить вручную ниже.</p>
      ) : (
        parts
          .filter((p) => p.list.length > 0)
          .map((p) => (
            <div key={p.title} className="mcp-cat-part">
              {p.title && <h3>{p.title}</h3>}
              <ul className="cards2">
                {p.list.map((e) => (
                  <CatalogCard key={e.id} entry={e} installed={have.has(e.id)} notify={notify} onDone={onDone} />
                ))}
              </ul>
            </div>
          ))
      )}
    </div>
  );
}

function ServerCard({
  s,
  onEdit,
  notify,
  vy,
}: {
  s: ServerView;
  onEdit: () => void;
  notify: (tone: Tone, text: string) => void;
  vy: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const id = s.config.id;
  const enabledTools = s.tools.filter((t) => t.enabled).length;

  const act = async (f: () => Promise<unknown>, ok?: string) => {
    setBusy(true);
    try {
      await f();
      if (ok) notify("ok", ok);
    } catch (e) {
      notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <li className={`card2 is-server is-${s.state}${open ? " is-open" : ""}`}>
      <ServiceMark id={markOf(s.config)} />
      <span className="card2-words">
        <button type="button" className="card2-open" aria-expanded={open} onClick={() => setOpen(!open)}>
          <span className="card2-name">{s.config.name}</span>
        </button>
        <span className="card2-state">
          <i aria-hidden="true" />
          {STATE_LABEL[s.state]}
          {s.state !== "failed" && s.tools.length > 0 && `, ${toolsLine(s.tools.length, enabledTools)}`}
        </span>
      </span>
      <Switch
        label={`Сервер ${s.config.name}`}
        checked={s.config.enabled}
        onChange={(v) => void act(() => invoke("mcp_set_enabled", { id, enabled: v }))}
      />
      {s.error && <div className="mcp-error">{s.error}</div>}
      <AnimatePresence initial={false}>
        {open && (
          <motion.div
            className="mcp-body"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ type: "spring", stiffness: 420, damping: 38 }}
          >
            <p className="mcp-where mono" title={s.serverInfo || undefined}>
              {where(s.config.transport)}
            </p>
            {s.tools.length === 0 ? (
              <p className="empty">Инструменты ещё не прочитаны — {tone(vy, "нажмите", "нажми")} «Проверить».</p>
            ) : (
              <ul className="mcp-tools">
                {s.tools.map((t) => (
                  <li key={t.name}>
                    <div className="mcp-tool-text">
                      <span className="mcp-tool-name">{t.title}</span>
                      <span className={`mcp-risk risk-${t.risk}`}>{RISK_LABEL[t.risk]}</span>
                      {t.description && <span className="mcp-tool-desc">{t.description}</span>}
                    </div>
                    <Switch
                      label={t.title}
                      checked={t.enabled}
                      onChange={(v) => void act(() => invoke("mcp_set_tool", { id, tool: t.name, enabled: v }))}
                    />
                  </li>
                ))}
              </ul>
            )}
            <div className="actions mcp-card-actions">
              <ConfirmButton
                label="Удалить"
                confirmLabel="Удалить?"
                disabled={busy}
                onConfirm={() => act(() => invoke("mcp_remove", { id }), "Сервер удалён")}
              />
              <button className="btn" disabled={busy} onClick={onEdit}>
                Изменить
              </button>
              <button
                className="btn"
                disabled={busy || !s.config.enabled}
                onClick={() =>
                  void act(() =>
                    invoke<number>("mcp_refresh", { id }).then((n) =>
                      notify("ok", `${s.config.name}: инструментов — ${n}`),
                    ),
                  )
                }
              >
                {busy ? "Проверяю…" : "Проверить"}
              </button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </li>
  );
}

export function McpSection({ notify, vy }: { notify: (tone: Tone, text: string) => void; vy: boolean }) {
  const serversState = useAsyncData<ServerView[]>(() => invoke<ServerView[]>("mcp_list"), [], {
    enabled: hasTauri(),
    initialData: hasTauri() ? [] : SAMPLE_SERVERS,
  });
  const [form, setForm] = useState<Draft | "import" | null>(null);

  useEffect(() => {
    if (!hasTauri()) return;
    const un = listen("mcp:changed", serversState.retry);
    return () => {
      void un.then((f) => f());
    };
  }, [serversState.retry]);

  if (serversState.status === "loading") return <p className="empty">Загружаю…</p>;
  const servers = serversState.status === "ready" ? serversState.data : [];
  const close = () => (setForm(null), serversState.retry());
  const total = servers
    .filter((s) => s.config.enabled)
    .reduce((n, s) => n + s.tools.filter((t) => t.enabled).length, 0);

  return (
    <>
      {total > 60 && (
        <div className="callout">
          Включено {total} инструментов. Описание каждого уходит модели в каждом запросе.{" "}
          {tone(vy, "Отключите", "Отключи")} лишние, чтобы я отвечал быстрее и точнее.
        </div>
      )}

      {serversState.status === "error" ? (
        <section className="group">
          <AsyncErrorBanner
            title="Не удалось загрузить список MCP-серверов"
            detail={serversState.error}
            onRetry={serversState.retry}
            compact
          />
        </section>
      ) : (
        servers.length > 0 && (
          <section className="group" aria-label="Подключено">
            <h2 className="is-over-cards">Подключено</h2>
            <ul className="cards2">
              {servers.map((s) => (
                <ServerCard key={s.config.id} s={s} notify={notify} vy={vy} onEdit={() => setForm(draftOf(s))} />
              ))}
            </ul>
          </section>
        )
      )}

      {form !== null && form !== "import" && form.previousId && (
        <Group title={`Изменить «${form.name}»`}>
          <ServerForm key={form.previousId} initial={form} onDone={close} notify={notify} vy={vy} />
        </Group>
      )}

      <section className="group" aria-label="Каталог">
        <h2 className="is-over-cards">Каталог</h2>
        <Catalog servers={servers} notify={notify} onDone={serversState.retry} />
      </section>

      {form === "import" ? (
        <Group title="Импорт">
          <ImportForm onDone={close} notify={notify} vy={vy} />
        </Group>
      ) : form !== null && !form.previousId ? (
        <Group title="Новый сервер">
          <ServerForm key="new" initial={form} onDone={close} notify={notify} vy={vy} />
        </Group>
      ) : (
        <Group title="Нет в каталоге?">
          <Row label="Свой сервер MCP" hint="Программа на этом компьютере или адрес в сети.">
            <div className="mcp-add">
              <button type="button" className="btn" onClick={() => setForm("import")}>
                Вставить JSON
              </button>
              <button type="button" className="btn" onClick={() => setForm(emptyDraft())}>
                Добавить
              </button>
            </div>
          </Row>
        </Group>
      )}
    </>
  );
}
