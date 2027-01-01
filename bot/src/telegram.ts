// A thin Bot API client: JSON in, result out, one polite retry on 429.

export type Json = Record<string, unknown>;

export class TelegramError extends Error {
  constructor(
    readonly method: string,
    readonly code: number,
    readonly description: string,
    readonly retryAfter = 0,
  ) {
    super(`${method}: ${code} ${description}`);
  }
  /** The person stopped the bot or deleted the account. */
  get gone(): boolean {
    return this.code === 403 || /chat not found|user is deactivated/i.test(this.description);
  }
  get unchanged(): boolean {
    return /message is not modified/i.test(this.description);
  }
  /** The person pressed again before this edit finished: the newer one is on its way. */
  get superseded(): boolean {
    return /canceled by new edit/i.test(this.description);
  }
  /** Telegram could not fetch or accept one of the files. */
  get media(): boolean {
    return /http url|webpage|wrong file|file identifier|media|failed to get|wrong type/i.test(this.description);
  }
}

export interface TgUser {
  id: number;
  is_bot?: boolean;
  first_name: string;
  last_name?: string;
  username?: string;
  language_code?: string;
}

export interface TgChat {
  id: number;
  type: string;
  title?: string;
  username?: string;
}

export interface TgFile {
  file_id: string;
  file_size?: number;
  duration?: number;
}

export interface TgMessage {
  message_id: number;
  date: number;
  chat: TgChat;
  from?: TgUser;
  text?: string;
  caption?: string;
  photo?: TgFile[];
  video?: TgFile;
  animation?: TgFile;
  document?: TgFile;
  audio?: TgFile;
  voice?: TgFile;
  video_note?: TgFile;
  successful_payment?: TgPayment;
  /** Also when the Stars went back without our asking. */
  refunded_payment?: { telegram_payment_charge_id: string };
  /** The group has become a supergroup with another number. */
  migrate_to_chat_id?: number;
}

export interface TgPayment {
  currency: string;
  total_amount: number;
  invoice_payload: string;
  telegram_payment_charge_id: string;
  /** Unix seconds; only for subscriptions. */
  subscription_expiration_date?: number;
  is_recurring?: boolean;
  is_first_recurring?: boolean;
}

export interface Update {
  update_id: number;
  message?: TgMessage;
  callback_query?: { id: string; from: TgUser; message?: TgMessage; data?: string };
  inline_query?: { id: string; from: TgUser; query: string };
  pre_checkout_query?: {
    id: string;
    from: TgUser;
    currency: string;
    total_amount: number;
    invoice_payload: string;
  };
  my_chat_member?: {
    chat: TgChat;
    from: TgUser;
    new_chat_member: { status: string; can_invite_users?: boolean; can_restrict_members?: boolean };
  };
  chat_join_request?: { chat: TgChat; from: TgUser };
}

export class Telegram {
  /** How long each call took, for the line the Worker logs per update. */
  readonly log: string[] = [];
  constructor(
    private readonly token: string,
    private readonly fetcher: typeof fetch = (input, init) => fetch(input, init),
  ) {}

  call<T = unknown>(method: string, body: Json = {}): Promise<T> {
    return this.request<T>(method, {
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout(15_000),
    });
  }

  /** The same with files, which the body mentions as `attach://name`. */
  upload<T = unknown>(method: string, body: Json, files: (readonly [string, Blob])[]): Promise<T> {
    const form = new FormData();
    for (const [k, v] of Object.entries(body)) form.set(k, typeof v === "string" ? v : JSON.stringify(v));
    for (const [name, blob] of files) form.set(name, blob, `${name}.webm`);
    return this.request<T>(method, { body: form, signal: AbortSignal.timeout(28_000) });
  }

  private async request<T>(method: string, init: RequestInit, retry = true): Promise<T> {
    let res: Response;
    const started = Date.now();
    try {
      res = await this.fetcher(`https://api.telegram.org/bot${this.token}/${method}`, { method: "POST", ...init });
    } catch (e) {
      // Never let the URL (it holds the token) into an error or a log.
      throw new TelegramError(method, 0, e instanceof Error ? e.name : "network");
    }
    const data = (await res.json().catch(() => null)) as {
      ok: boolean;
      result: T;
      description?: string;
      parameters?: { retry_after?: number };
    } | null;
    this.log.push(`${method} ${Date.now() - started}`);
    if (data?.ok) return data.result;
    const wait = data?.parameters?.retry_after ?? 0;
    this.log.push(`${method} ${res.status} ${wait}`);
    if (res.status === 429 && retry && wait <= 3) {
      await new Promise((done) => setTimeout(done, wait * 1000 + 100));
      return this.request<T>(method, { ...init, signal: AbortSignal.timeout(15_000) }, false);
    }
    throw new TelegramError(method, res.status, data?.description ?? "no answer", wait);
  }

  async download(fileId: string): Promise<ArrayBuffer> {
    const file = await this.call<{ file_path?: string }>("getFile", { file_id: fileId });
    if (!file.file_path) throw new TelegramError("getFile", 0, "no path");
    try {
      const res = await this.fetcher(`https://api.telegram.org/file/bot${this.token}/${file.file_path}`, {
        signal: AbortSignal.timeout(15_000),
      });
      if (!res.ok) throw new TelegramError("file", res.status, "download failed");
      return await res.arrayBuffer();
    } catch (e) {
      if (e instanceof TelegramError) throw e;
      throw new TelegramError("file", 0, "network");
    }
  }
}
