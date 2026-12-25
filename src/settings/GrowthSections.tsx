// Settings for what was added in 0.3: «Наставник» (short-video budget,
// strict hours, what the user grows in, the if-then plan), «Календарь»
// (working day and Google Calendar sync with the user's own OAuth client)
// and «Telegram» (the user's own bot: token, binding, schedule).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage, isTauri } from "../lib/ipc";
import { settingsPlatformCopy } from "../lib/platform";
import { tone } from "../lib/tone";
import { AsyncErrorBanner } from "../ui/AsyncErrorBanner";
import type { SaveMode } from "./autoSave";
import { ClampedNumberInput, ClearableTimeInput, ConfirmButton, Group, ListTextarea, Row, Switch } from "./controls";
import type { Settings } from "./SettingsApp";

type Tone = "ok" | "error" | "info";
type SetFn = (patch: (s: Settings) => Settings, mode?: SaveMode) => void;
interface Props {
  draft: Settings;
  set: SetFn;
  notify: (tone: Tone, text: string) => void;
}

const TRACKS: Array<{ id: string; label: string; hint: string }> = [
  { id: "code", label: "Программирование", hint: "Вопросы и «что выведет код» в ленте, игра на счёт." },
  { id: "english", label: "Английский", hint: "Слова с интервальным повторением, игра на скорость." },
  { id: "mind", label: "Логика и счёт", hint: "Задачки на смекалку, устный счёт, судоку и таблица Шульте." },
  { id: "body", label: "Спорт и тело", hint: "Разминки на 3 минуты, дыхание, тренировка в плане дня." },
  { id: "projects", label: "Свои проекты", hint: "Шаги по папкам проектов и глубокая работа утром." },
];

export function MentorSection({ draft, set }: Props) {
  const m = draft.mentor;
  const put = (patch: Partial<Settings["mentor"]>, mode: SaveMode = "immediate") =>
    set((s) => ({ ...s, mentor: { ...s.mentor, ...patch } }), mode);
  return (
    <>
      <Group title="Короткие видео">
        <Row
          label="Следить за короткими видео"
          hint="TikTok, YouTube Shorts, Reels и VK Клипы в браузере и приложении TikTok. Когда минуты кончаются, Джарвис закрывает вкладку и предлагает замену."
        >
          <Switch label="Следить за короткими видео" checked={m.guard} onChange={(v) => put({ guard: v })} />
        </Row>
        <Row label="Минут коротких видео в день">
          <ClampedNumberInput
            min={0}
            max={240}
            value={m.shortMinutes}
            onChange={(v) => put({ shortMinutes: v }, "debounced")}
          />
        </Row>
        <Row
          label="Минут YouTube в день"
          hint="Учебные ролики не считаются: по словам в названии или после «Это была учёба»."
        >
          <ClampedNumberInput
            min={0}
            max={480}
            value={m.youtubeMinutes}
            onChange={(v) => put({ youtubeMinutes: v }, "debounced")}
          />
        </Row>
        <Row
          label="Польза добавляет минуты"
          hint="Лента, игра, разминка и фокус дают ещё до 20 минут в день: сначала полезное, потом приятное."
        >
          <Switch label="Польза добавляет минуты" checked={m.earn} onChange={(v) => put({ earn: v })} />
        </Row>
        <Row
          label="Строго во время фокуса"
          hint="Пока идёт фокус или блок «Работа», «Учёба», «Проекты» в календаре, короткие видео закрываются сразу."
        >
          <Switch label="Строго во время фокуса" checked={m.strictFocus} onChange={(v) => put({ strictFocus: v })} />
        </Row>
        <Row
          label="Тихие часы"
          hint="Ночью лента крадёт сон. В эти часы короткие видео закрываются сразу. Пусто — выключено."
        >
          <span className="row-pair">
            <ClearableTimeInput
              value={m.nightFrom}
              ariaLabel="С"
              onChange={(v, mode) => put({ nightFrom: v }, mode ?? "debounced")}
            />
            <span>—</span>
            <ClearableTimeInput
              value={m.nightTo}
              ariaLabel="До"
              onChange={(v, mode) => put({ nightTo: v }, mode ?? "debounced")}
            />
          </span>
        </Row>
        <Row label="Говорить вслух" hint="«TikTok уже десять минут. Я закрыл…» — голосом Джарвиса.">
          <Switch label="Говорить вслух" checked={m.speak} onChange={(v) => put({ speak: v })} />
        </Row>
      </Group>

      <Group title="Что я развиваю">
        {TRACKS.map((t) => (
          <Row key={t.id} label={t.label} hint={t.hint}>
            <Switch
              label={t.label}
              checked={m.tracks.includes(t.id)}
              onChange={(v) =>
                put({ tracks: v ? [...m.tracks.filter((x) => x !== t.id), t.id] : m.tracks.filter((x) => x !== t.id) })
              }
            />
          </Row>
        ))}
      </Group>

      <Group title="Мой план на момент тяги">
        <Row
          label="Если потянет в ленту, то я…"
          hint="Свой план «если — то» срабатывает намного чаще простого намерения. Джарвис покажет его, когда закроет ленту."
          wide
        >
          <input
            value={m.ifThen}
            placeholder="сделаю 20 приседаний и одну карточку английского"
            onChange={(e) => put({ ifThen: e.target.value }, "debounced")}
          />
        </Row>
        <Row
          label="Слова учебных видео"
          hint="Через запятую. Ролик с таким словом в названии не тратит минуты YouTube."
          wide
        >
          <ListTextarea
            rows={3}
            values={m.learningWords}
            separator=","
            onChange={(learningWords) => put({ learningWords }, "debounced")}
          />
        </Row>
      </Group>
    </>
  );
}

interface SyncStatus {
  connected: boolean;
  account: string;
  clientId: string;
  hasSecret: boolean;
  syncing: boolean;
  connecting: boolean;
  lastSync: string | null;
  error: string | null;
}

export function CalendarSection({ draft, set, notify }: Props) {
  const p = draft.planner;
  const vy = draft.persona.address === "vy";
  const platformCopy = settingsPlatformCopy();
  const put = (patch: Partial<Settings["planner"]>, mode: SaveMode = "immediate") =>
    set((s) => ({ ...s, planner: { ...s.planner, ...patch } }), mode);
  const [st, setSt] = useState<SyncStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [clientId, setClientId] = useState("");
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  const reqRef = useRef(0);

  const refresh = useCallback(() => {
    if (!isTauri()) return;
    const seq = ++reqRef.current;
    void invoke<SyncStatus>("planner_google_status")
      .then((s) => {
        if (seq !== reqRef.current) return;
        setSt(s);
        setStatusError(null);
        setClientId((prev) => prev || s.clientId);
      })
      .catch((e) => {
        if (seq !== reqRef.current) return;
        setStatusError(errorMessage(e));
      });
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    refresh();
    const unlistenPromise = listen("planner:sync", refresh);
    return () => {
      reqRef.current += 1;
      void unlistenPromise.then((fn) => fn());
    };
  }, [refresh]);

  const run = async (cmd: string, args: Record<string, unknown> = {}, ok?: string) => {
    if (!isTauri()) {
      notify("info", "Доступно только в установленном приложении Джарвис.");
      return;
    }
    setBusy(true);
    try {
      const s = await invoke<SyncStatus>(cmd, args);
      setSt(s);
      setStatusError(null);
      if (cmd === "planner_google_connect") setSecret("");
      if (ok) notify("ok", ok);
    } catch (e) {
      notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Group title="Планировщик">
        <Row label="Рабочий день" hint="«Спланировать день» ставит глубокую работу и учёбу внутрь него.">
          <span className="row-pair">
            <input
              type="time"
              value={p.workStart}
              onChange={(e) => put({ workStart: e.target.value }, "debounced")}
              aria-label="Начало"
            />
            <span>—</span>
            <input
              type="time"
              value={p.workEnd}
              onChange={(e) => put({ workEnd: e.target.value }, "debounced")}
              aria-label="Конец"
            />
          </span>
        </Row>
        <Row
          label="Напоминать на острове за, мин"
          hint="Остров откроется с событием и кнопкой «Фокус», а в компактном виде покажет обратный отсчёт. 0 — не напоминать."
        >
          <ClampedNumberInput
            min={0}
            max={60}
            value={p.islandRemind}
            onChange={(v) => put({ islandRemind: v }, "debounced")}
          />
        </Row>
        <Row
          label="Окно календаря"
          hint="Как в Google: неделя, день, месяц, перетаскивание и растягивание событий. Клавиши T, D, W, M, C."
        >
          <button
            type="button"
            className="btn"
            onClick={() => {
              if (!isTauri()) {
                notify("info", "Окно планировщика доступно в приложении Джарвис.");
                return;
              }
              void invoke("planner_open", { date: null }).catch((e) => notify("error", errorMessage(e)));
            }}
          >
            Открыть планировщик
          </button>
        </Row>
      </Group>

      <Group title="Google Календарь">
        {statusError && (
          <AsyncErrorBanner
            title="Не удалось проверить статус Google Календаря"
            detail={statusError}
            onRetry={refresh}
            compact
          />
        )}
        <Row
          label={st?.connected ? `Подключён${st.account ? `: ${st.account}` : ""}` : "Не подключён"}
          hint={
            st?.error
              ? st.error
              : st?.connected
                ? st.syncing
                  ? "Синхронизация…"
                  : st.lastSync
                    ? `Синхронизирован ${new Date(st.lastSync).toLocaleString("ru-RU")}. События ходят в обе стороны: появятся и в Google Календаре на телефоне.`
                    : "Первая синхронизация скоро начнётся."
                : "Свой ключ Google: Джарвис не ходит через чужие серверы."
          }
        >
          {st?.connected ? (
            <span className="row-pair">
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => void run("planner_google_sync", {}, "Синхронизировано")}
              >
                {busy || st.syncing ? "Синхронизация…" : "Синхронизировать"}
              </button>
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => void run("planner_google_disconnect", {}, "Google Календарь отключён")}
              >
                Отключить
              </button>
            </span>
          ) : null}
        </Row>
        {!st?.connected && (
          <>
            <Row label="Идентификатор клиента (Client ID)" wide>
              <input
                className="mono"
                value={clientId}
                spellCheck={false}
                placeholder="123…apps.googleusercontent.com"
                onChange={(e) => setClientId(e.target.value.trim())}
              />
            </Row>
            <Row
              label="Секрет клиента (Client secret)"
              hint={
                st?.hasSecret
                  ? `Сохранён в ${platformCopy.keyStoreLocation}. ${tone(vy, "Оставьте", "Оставь")} пустым, чтобы не менять.`
                  : undefined
              }
              wide
            >
              <input
                className="mono"
                type="password"
                value={secret}
                spellCheck={false}
                placeholder={st?.hasSecret ? "••••••••" : "GOCSPX-…"}
                onChange={(e) => setSecret(e.target.value.trim())}
              />
            </Row>
            <Row
              label="Войти через Google"
              hint={
                st?.connecting
                  ? `${tone(vy, "Откройте", "Открой")} браузер и ${tone(vy, "подтвердите", "подтверди")} доступ…`
                  : `Откроется браузер: ${tone(vy, "выберите", "выбери")} аккаунт и ${tone(vy, "разрешите", "разреши")} доступ к календарю.`
              }
            >
              <button
                type="button"
                className="btn btn-solid"
                disabled={busy || !clientId}
                onClick={() =>
                  void run("planner_google_connect", { clientId, clientSecret: secret }, "Google Календарь подключён")
                }
              >
                {busy ? "Жду браузер…" : "Подключить"}
              </button>
            </Row>
            <div className="howto">
              <b>Как получить ключ (один раз, 5 минут)</b>
              <ol>
                <li>
                  {tone(vy, "Откройте", "Открой")} <span className="mono">console.cloud.google.com</span> и{" "}
                  {tone(vy, "создайте", "создай")} проект.
                </li>
                <li>
                  «API и сервисы» (APIs & Services) → «Библиотека» (Library) → {tone(vy, "включите", "включи")}{" "}
                  <b>Google Calendar API</b>.
                </li>
                <li>
                  «Окно запроса доступа» (OAuth consent screen): тип «Внешний» (External),{" "}
                  {tone(vy, "добавьте", "добавь")} свою почту в тестовые пользователи (Test users). Чтобы доступ не
                  истекал через 7 дней, {tone(vy, "нажмите", "нажми")} «Опубликовать приложение» (Publish app).
                </li>
                <li>
                  «Учётные данные» (Credentials) → «Создать учётные данные» (Create credentials) → «Идентификатор
                  клиента OAuth» (OAuth client ID) → тип <b>«Приложение для ПК» (Desktop app)</b>.
                </li>
                <li>
                  {tone(vy, "Скопируйте", "Скопируй")} идентификатор и секрет клиента сюда и{" "}
                  {tone(vy, "нажмите", "нажми")} «Подключить».
                </li>
              </ol>
            </div>
          </>
        )}
      </Group>
    </>
  );
}

interface BotStatus {
  hasToken: boolean;
  username: string;
  bound: boolean;
  running: boolean;
  error: string | null;
  link: string | null;
}

export function TelegramSection({ draft, set, notify }: Props) {
  const t = draft.telegram;
  const vy = draft.persona.address === "vy";
  const platformCopy = settingsPlatformCopy();
  const put = (patch: Partial<Settings["telegram"]>, mode: SaveMode = "immediate") =>
    set((s) => ({ ...s, telegram: { ...s.telegram, ...patch } }), mode);
  const [st, setSt] = useState<BotStatus | null>(null);
  const [statusError, setStatusError] = useState<string | null>(null);
  const [token, setToken] = useState("");
  const [busy, setBusy] = useState(false);
  const reqRef = useRef(0);

  const refresh = useCallback(() => {
    if (!isTauri()) return;
    const seq = ++reqRef.current;
    void invoke<BotStatus>("telegram_status")
      .then((next) => {
        if (seq !== reqRef.current) return;
        setSt(next);
        setStatusError(null);
      })
      .catch((e) => {
        if (seq !== reqRef.current) return;
        // Background polling updates inline error banner without spamming toasts.
        setStatusError(errorMessage(e));
      });
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    refresh();
    const id = window.setInterval(refresh, 4000);
    return () => {
      reqRef.current += 1;
      window.clearInterval(id);
    };
  }, [refresh]);

  const run = async (cmd: string, args: Record<string, unknown> = {}, ok?: string): Promise<boolean> => {
    if (!isTauri()) {
      notify("info", "Доступно только в установленном приложении Джарвис.");
      return false;
    }
    setBusy(true);
    try {
      setSt(await invoke<BotStatus>(cmd, args));
      setStatusError(null);
      if (ok) notify("ok", ok);
      return true;
    } catch (e) {
      notify("error", errorMessage(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <Group title="Бот">
        {statusError && (
          <AsyncErrorBanner
            title="Не удалось проверить статус Telegram-бота"
            detail={statusError}
            onRetry={refresh}
            compact
          />
        )}
        <Row
          label={st?.hasToken ? (st.username ? `@${st.username}` : "Токен сохранён") : "Бот не настроен"}
          hint={
            st?.error ??
            (st?.hasToken
              ? st.bound
                ? "Чат привязан. Бот работает, пока включён компьютер; сообщения за это время Telegram хранит сутки."
                : "Осталось привязать свой чат."
              : `${tone(vy, "Создайте", "Создай")} бота у @BotFather в Telegram (/newbot) и ${tone(vy, "вставьте", "вставь")} токен.`)
          }
        >
          {st?.hasToken && (
            <ConfirmButton
              label="Удалить токен"
              confirmLabel="Удалить?"
              className="btn btn-danger"
              disabled={busy}
              onConfirm={async () => {
                await run("telegram_set_token", { token: "" }, "Токен удалён");
              }}
            />
          )}
        </Row>
        {!st?.hasToken && (
          <Row label="Токен от @BotFather" hint={`Хранится в ${platformCopy.keyStoreLocation}.`} wide>
            <span className="row-pair is-grow">
              <input
                className="mono"
                type="password"
                value={token}
                spellCheck={false}
                placeholder="123456789:AA…"
                onChange={(e) => setToken(e.target.value.trim())}
              />
              <button
                type="button"
                className="btn btn-solid"
                disabled={busy || !token}
                onClick={async () => {
                  const ok = await run("telegram_set_token", { token }, "Токен сохранён");
                  if (ok) setToken("");
                }}
              >
                {busy ? "Проверяю…" : "Сохранить"}
              </button>
            </span>
          </Row>
        )}
        {st?.hasToken && (
          <Row
            label={st.bound ? "Свой чат привязан" : "Привязать свой чат"}
            hint={
              st.link
                ? `${tone(vy, "Откройте", "Открой")} ссылку на телефоне и ${tone(vy, "нажмите", "нажми")} «Start». Ссылка одноразовая.`
                : `Бот отвечает только одному чату — ${tone(vy, "вашему", "твоему")}.`
            }
          >
            {st.bound ? (
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => void run("telegram_unbind", {}, "Чат отвязан")}
              >
                Отвязать
              </button>
            ) : st.link ? (
              <span className="mono selectable">{st.link}</span>
            ) : (
              <button type="button" className="btn btn-solid" disabled={busy} onClick={() => void run("telegram_pair")}>
                Получить ссылку
              </button>
            )}
          </Row>
        )}
      </Group>
      <Group title="Что бот делает сам">
        <Row label="Бот включён">
          <Switch label="Бот включён" checked={t.enabled} onChange={(v) => put({ enabled: v })} />
        </Row>
        <Row
          label="Утренний план"
          hint={`План дня, задачи и ${tone(vy, "ваш", "твой")} план «если — то». Пусто — не присылать.`}
        >
          <ClearableTimeInput
            value={t.morning}
            ariaLabel="Время утреннего плана"
            onChange={(v, mode) => put({ morning: v }, mode ?? "debounced")}
          />
        </Row>
        <Row label="Вечерний итог" hint="Статистика дня и итог из трёх вопросов. Пусто — не присылать.">
          <ClearableTimeInput
            value={t.evening}
            ariaLabel="Время вечернего итога"
            onChange={(v, mode) => put({ evening: v }, mode ?? "debounced")}
          />
        </Row>
        <Row label="Напоминать о событии за, мин" hint="0 — не напоминать. С кнопкой «Начать фокус на компьютере».">
          <ClampedNumberInput
            min={0}
            max={120}
            value={t.remindBefore}
            onChange={(v) => put({ remindBefore: v }, "debounced")}
          />
        </Row>
        <Row
          label="Просьбы Джарвису с телефона"
          hint="Обычное сообщение боту — задача Джарвису на компьютере. Всё, что что-то меняет, ждёт подтверждения на компьютере."
        >
          <Switch label="Просьбы с телефона" checked={t.agent} onChange={(v) => put({ agent: v })} />
        </Row>
      </Group>
    </>
  );
}
