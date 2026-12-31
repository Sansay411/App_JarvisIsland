// Settings -> «Модель» -> «Аккаунты»: ChatGPT by subscription (through
// OpenAI's Codex CLI, src-tauri/src/ai/chatgpt.rs), Gemini by Google account
// (through Google's Antigravity CLI, src-tauri/src/ai/antigravity.rs) and
// Claude by API key (Anthropic doesn't let other apps use a claude.ai
// subscription).

import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage } from "../lib/ipc";
import { hasTauri } from "../lib/workspace-ipc";
import { BrandMark, brandOf } from "../ui/BrandMark";
import { type CliAccount, limitText, planLabel } from "./accountText";
import { ConfirmButton, Group, Row } from "./controls";
import type { AccountId } from "./settingsMode";

type CliAccountId = "chatgpt" | "antigravity";

const CLAUDE_KEYS = "https://platform.claude.com/settings/keys";

/** Accounts that work through the service's own CLI on this computer. */
const CLI: Record<
  CliAccountId,
  { label: string; help: string; signIn: string; install: string; waiting: string; offer: string; out: string }
> = {
  chatgpt: {
    label: "ChatGPT",
    help: "https://learn.chatgpt.com/docs/codex/cli",
    signIn: "Войти через ChatGPT",
    install:
      "Джарвис отвечает по вашей подписке ChatGPT через Codex CLI от OpenAI. Установите его один раз: npm i -g @openai/codex",
    waiting: "Завершите вход на странице OpenAI в браузере.",
    offer:
      "Ответы по вашей подписке ChatGPT, без API-ключа. Вход открывается на сайте OpenAI, пароль Джарвис не видит.",
    out: "Codex на этом компьютере вышел из ChatGPT",
  },
  antigravity: {
    label: "Gemini (Antigravity)",
    help: "https://antigravity.google/docs/getting-started/?tab=cli",
    signIn: "Войти через Google",
    install:
      "Gemini Helium по вашему аккаунту Google, без API-ключа. Нужен Antigravity CLI от Google, ставится один раз.",
    waiting: "Завершите вход на странице Google в браузере.",
    offer:
      "Gemini Helium по вашему аккаунту Google, без API-ключа. Вход открывается на сайте Google, пароль Джарвис не видит.",
    out: "Antigravity CLI на этом компьютере вышел из Google",
  },
};

function openLink(url: string) {
  if (hasTauri()) void invoke("open_url", { url }).catch(() => {});
}

type Notify = (tone: "ok" | "error" | "info", text: string) => void;

function useCliAccount(id: CliAccountId, onUse: (id: AccountId) => void, notify: Notify, qa?: CliAccount | null) {
  const [account, setAccount] = useState<CliAccount | null>(qa ?? null);
  const [loading, setLoading] = useState(false);
  const [signingIn, setSigningIn] = useState(false);
  const alive = useRef(true);

  const refresh = useCallback(async () => {
    if (!hasTauri()) return;
    setLoading(true);
    try {
      const a = await invoke<CliAccount>(`${id}_account`);
      if (alive.current) setAccount(a);
    } catch (e) {
      if (alive.current) setAccount({ installed: true, signedIn: false, limits: [], error: errorMessage(e) });
    } finally {
      if (alive.current) setLoading(false);
    }
  }, [id]);

  useEffect(() => {
    alive.current = true;
    void refresh();
    return () => {
      alive.current = false;
    };
  }, [refresh]);

  const signIn = async () => {
    setSigningIn(true);
    try {
      const a = await invoke<CliAccount>(`${id}_login`);
      setAccount(a);
      if (a.signedIn) {
        onUse(id);
        notify("ok", `${CLI[id].label}: аккаунт подключён`);
      }
    } catch (e) {
      const text = errorMessage(e);
      // The user's own «Отмена» needs no message.
      if (!/отмен/i.test(text)) notify("error", text);
    } finally {
      setSigningIn(false);
    }
  };

  const signOut = async () => {
    try {
      await invoke(`${id}_logout`);
      notify("ok", CLI[id].out);
    } catch (e) {
      notify("error", errorMessage(e));
    }
    await refresh();
  };

  return { id, account, loading, signingIn, refresh, signIn, signOut };
}

function CliAccountRow({
  state,
  active,
  onUse,
}: {
  state: ReturnType<typeof useCliAccount>;
  active: string;
  onUse: (id: AccountId) => void;
}) {
  const { id, account, loading, signingIn, refresh, signIn } = state;
  const text = CLI[id];
  const hint = !account
    ? "Проверяю подключение…"
    : account.error
      ? account.error
      : !account.installed
        ? text.install
        : signingIn
          ? text.waiting
          : account.signedIn
            ? [planLabel(account.plan), account.email, ...account.limits.map((l) => limitText(l))]
                .filter(Boolean)
                .join(", ") || "Аккаунт подключён."
            : text.offer;
  return (
    <Row label={text.label} hint={hint} mark={<BrandMark brand={brandOf(id)} />} group>
      <div className="inline">
        {account && !account.installed ? (
          <>
            <button type="button" className="btn" onClick={() => openLink(text.help)}>
              Как установить
            </button>
            <button type="button" className="btn" disabled={loading} onClick={() => void refresh()}>
              Проверить снова
            </button>
          </>
        ) : signingIn ? (
          <button type="button" className="btn" onClick={() => void invoke(`${id}_login_cancel`).catch(() => {})}>
            Отмена
          </button>
        ) : account?.signedIn ? (
          active === id ? (
            <span className="ok-text">Отвечает сейчас</span>
          ) : (
            <button type="button" className="btn" onClick={() => onUse(id)}>
              Использовать
            </button>
          )
        ) : account?.error ? (
          <button type="button" className="btn" disabled={loading} onClick={() => void refresh()}>
            Проверить снова
          </button>
        ) : (
          <button type="button" className="btn" disabled={!account || loading} onClick={() => void signIn()}>
            {text.signIn}
          </button>
        )}
      </div>
    </Row>
  );
}

export function Accounts({
  active,
  claudeKey,
  claudeCode,
  onUse,
  notify,
  qa,
  qaAntigravity,
}: {
  /** Preset the answers come from now. */
  active: string;
  claudeKey: boolean;
  claudeCode: boolean;
  onUse: (id: AccountId) => void;
  notify: Notify;
  qa?: CliAccount | null;
  qaAntigravity?: CliAccount | null;
}) {
  const chatgpt = useCliAccount("chatgpt", onUse, notify, qa);
  const antigravity = useCliAccount("antigravity", onUse, notify, qaAntigravity);
  const chatgptIn = !!chatgpt.account?.signedIn;
  const antigravityIn = !!antigravity.account?.signedIn;

  return (
    <Group title="Аккаунты">
      <CliAccountRow state={antigravity} active={active} onUse={onUse} />
      <CliAccountRow state={chatgpt} active={active} onUse={onUse} />
      <Row
        label="Claude"
        mark={<BrandMark brand="claude" />}
        hint={
          claudeKey
            ? "Подключён по ключу Claude Console."
            : "Подключается по API-ключу Claude Console. Вход с подпиской Pro и Max Anthropic сторонним приложениям не разрешает."
        }
        group
      >
        <div className="inline">
          {active === "anthropic" ? (
            claudeKey ? (
              <span className="ok-text">Отвечает сейчас</span>
            ) : (
              <button type="button" className="btn" onClick={() => openLink(CLAUDE_KEYS)}>
                Получить ключ
              </button>
            )
          ) : (
            <button type="button" className="btn" onClick={() => onUse("anthropic")}>
              {claudeKey ? "Использовать" : "Подключить"}
            </button>
          )}
        </div>
      </Row>
      {(chatgptIn || antigravityIn || claudeCode) && (
        <details className="more">
          <summary>Ещё об аккаунтах</summary>
          {antigravityIn && (
            <Row
              label="Выйти из Google в Antigravity"
              hint="Вход общий с Antigravity CLI: он тоже выйдет из аккаунта на этом компьютере. Запросы идут по условиям Antigravity: Google может использовать их для улучшения продуктов, это отключается в настройках Antigravity."
              group
            >
              <ConfirmButton label="Выйти" confirmLabel="Выйти?" onConfirm={antigravity.signOut} />
            </Row>
          )}
          {chatgptIn && (
            <Row
              label="Выйти из ChatGPT"
              hint="Вход общий с Codex CLI: он тоже выйдет из аккаунта на этом компьютере."
              group
            >
              <ConfirmButton label="Выйти" confirmLabel="Выйти?" onConfirm={chatgpt.signOut} />
            </Row>
          )}
          {claudeCode && (
            <Row
              label="Claude Code"
              hint="Найден на компьютере. Скажите «поручи это Claude Code», и он выполнит задачу по коду со своим входом."
            >
              <span className="ok-text">Установлен</span>
            </Row>
          )}
        </details>
      )}
    </Group>
  );
}
