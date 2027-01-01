// The subscription of Jarvis Cloud in Settings → «Модель»: where to get it and
// the field for the access code the bot gives after a payment.
import { invoke } from "@tauri-apps/api/core";
import { type FormEvent, useId, useState } from "react";
import { errorMessage, ipc } from "../lib/ipc";
import { hasTauri } from "../lib/workspace-ipc";
import type { CloudStatus } from "./cloudQuota";
import type { AssistantMode } from "./settingsMode";

export const SUBSCRIBE_URL = "https://t.me/desk_voice_bot?start=pro";

export function CodeForm({ onOpened }: { onOpened: (status: CloudStatus) => void }) {
  const id = useId();
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!code.trim() || busy || !hasTauri()) return;
    setBusy(true);
    setError(null);
    try {
      onOpened(await invoke<CloudStatus>("cloud_activate", { code }));
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="cloud-code" onSubmit={(e) => void submit(e)}>
      <label htmlFor={id}>Код доступа</label>
      <div className="cloud-code-row">
        <input
          id={id}
          className="mono"
          value={code}
          placeholder="JV-XXXXX-XXXXX-XXXXX-XXXXX"
          spellCheck={false}
          autoComplete="off"
          aria-invalid={!!error}
          aria-describedby={error ? `${id}-error` : undefined}
          onChange={(e) => {
            setCode(e.target.value);
            setError(null);
          }}
        />
        <button type="submit" className="btn" disabled={busy || !code.trim()}>
          {busy ? "Подключаю…" : "Подключить"}
        </button>
      </div>
      {error && (
        <p id={`${id}-error`} className="error-text" role="alert">
          {error}
        </p>
      )}
    </form>
  );
}

export function CloudOffer({
  onOpened,
  onChooseMode,
}: {
  onOpened: (status: CloudStatus) => void;
  onChooseMode?: (mode: AssistantMode) => void;
}) {
  return (
    <div className="cloud-offer" role="region" aria-label="Подписка Jarvis Cloud">
      <div className="cloud-offer-head">
        <div>
          <h3>Подписка не подключена</h3>
          <p>
            Jarvis Cloud отвечает без ключей и настройки, ищет в интернете и понимает экран. Подписчикам автор отвечает
            без очереди. Цена и условия видны в Telegram до оплаты.
          </p>
        </div>
        <button type="button" className="btn btn-primary" onClick={() => void ipc.openUrl(SUBSCRIBE_URL)}>
          Оформить в Telegram
        </button>
      </div>
      <CodeForm onOpened={onOpened} />
      {onChooseMode && (
        <div className="cloud-offer-free">
          <span>Без подписки Джарвис работает с вашим аккаунтом, ключом или моделью на компьютере.</span>
          <div className="cloud-quota-callout-actions">
            <button type="button" className="btn" onClick={() => onChooseMode("own")}>
              Свой аккаунт
            </button>
            <button type="button" className="btn" onClick={() => onChooseMode("local")}>
              На компьютере
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
