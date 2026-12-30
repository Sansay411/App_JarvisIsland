// The one message. Every screen is painted into the same chat message; a new
// message appears only when the person must be notified, and then the previous
// one goes away.

import { copy } from "./copy";
import { emojiIds, type Ids, withEmoji, withIcons } from "./emoji";
import gifs from "./gifs.json";
import type { Store, User } from "./store";
import { type Json, type Telegram, TelegramError } from "./telegram";
import type { Attachment, Scene, Screen } from "./ui";

export const SCENES = Object.keys(gifs) as Scene[];
/** `home-1a2b3c4d`: changes with the picture, so a new one is uploaded by itself. */
export const gifName = (scene: Scene) => `${scene}-${gifs[scene]}`;

let known: Map<string, string> | null = null;
export function forgetMedia(): void {
  known = null;
}

interface SentMessage {
  message_id: number;
  rich_message?: { blocks?: { type: string; animation?: { file_id: string }; video?: { file_id: string } }[] };
  animation?: { file_id: string };
}

const TYPE: Record<Attachment["kind"], string> = {
  photo: "photo",
  video: "video",
  animation: "animation",
  document: "document",
  audio: "audio",
  voice_note: "voice_note",
};
const FILE_TAG = /<(img|video|audio|tg-document) src="tg:\/\/\w+\?id=f\d+"\/?>(<\/\1>)?/g;

export class Stage {
  constructor(
    private readonly tg: Telegram,
    private readonly store: Store,
    private readonly origin: string,
  ) {}

  private async media(): Promise<Map<string, string>> {
    known ??= new Map(Object.entries(await this.store.media()));
    return known;
  }

  gifUrl(scene: Scene): string {
    return `${this.origin}/gif/${gifName(scene)}.mp4`;
  }

  async gifId(scene: Scene): Promise<string | undefined> {
    return (await this.media()).get(gifName(scene));
  }

  body(screen: Screen, gif: string | null, files = true, ids: Ids | null = null): Json {
    const media: Json[] = gif ? [{ id: "gif", media: { type: "animation", media: gif } }] : [];
    if (files)
      for (const [i, f] of (screen.files ?? []).entries())
        media.push({ id: `f${i}`, media: { type: TYPE[f.kind], media: f.id } });
    const html = withEmoji(files ? screen.html : screen.html.replace(FILE_TAG, ""), ids);
    return {
      rich_message: {
        html: `${gif ? '<video src="tg://video?id=gif"></video>' : ""}${html}`,
        skip_entity_detection: true,
        ...(media.length && { media }),
      },
      reply_markup: { inline_keyboard: withIcons(screen.keys, ids) },
    };
  }

  /** Sends or edits; what Telegram refuses (emoji, a file) is left out and tried again. */
  private async paint(
    method: "sendRichMessage" | "editMessageText",
    target: Json,
    screen: Screen,
  ): Promise<number | null> {
    const url = this.gifUrl(screen.scene);
    let [saved, ids] = await Promise.all([this.gifId(screen.scene), emojiIds(this.store)]);
    const tries: [string | null, boolean][] = [[url, true], [null, true], [null, false]]; // biome-ignore format: a small table
    if (saved) tries.unshift([saved, true]);
    for (let i = 0; ; ) {
      const [gif, files] = tries[i] as [string | null, boolean];
      try {
        const message = await this.tg.call<SentMessage>(method, { ...target, ...this.body(screen, gif, files, ids) });
        if (gif === url) await this.learn(screen.scene, message);
        return message.message_id ?? null;
      } catch (e) {
        if (!(e instanceof TelegramError) || e.unchanged || e.superseded || e.gone || e.code !== 400) throw e;
        if (e.media && i < tries.length - 1) {
          console.warn(`${screen.scene}:`, e.message);
          if (gif && gif === saved) {
            (await this.media()).delete(gifName(screen.scene));
            await this.store.dropMedia(gifName(screen.scene));
          }
          i += 1;
        } else if (ids && !/message to edit|can't be edited/i.test(e.description)) {
          // Only this one painting goes without them; the reason is kept to look into.
          console.warn(`${screen.scene} without emoji:`, e.message);
          await this.store.set("emoji_refused", `${new Date().toISOString()} ${screen.scene} ${e.message}`);
          ids = null;
        } else throw e;
      }
    }
  }

  private async learn(scene: Scene, message: SentMessage): Promise<void> {
    const block = message.rich_message?.blocks?.find((b) => b.animation || b.video);
    const id = message.animation?.file_id ?? block?.animation?.file_id ?? block?.video?.file_id;
    if (!id) return;
    (await this.media()).set(gifName(scene), id);
    await this.store.saveMedia(gifName(scene), id);
  }

  /** Repaints the current message; opens a new one when it is gone. */
  async show(u: User, screen: Screen, mode = ""): Promise<void> {
    if (!u.screen_id) return void (await this.push(u, screen, { mode }));
    const saveMode = u.mode === mode ? null : this.store.patch(u.id, { mode });
    u.mode = mode;
    try {
      await this.paint("editMessageText", { chat_id: u.id, message_id: u.screen_id }, screen);
    } catch (e) {
      if (!(e instanceof TelegramError)) throw e;
      if (e.unchanged || e.superseded) return;
      if (e.gone) return void (await this.store.patch(u.id, { blocked: 1 }));
      if (e.code !== 400) throw e;
      await this.push(u, screen, { mode });
    } finally {
      await saveMode;
    }
  }

  /** A new message instead of the old one. Returns false when the person stopped the bot. */
  async push(u: User, screen: Screen, o: { mode?: string; notify?: boolean } = {}): Promise<boolean> {
    let id: number | null;
    try {
      id = await this.paint("sendRichMessage", { chat_id: u.id, disable_notification: !o.notify }, screen);
    } catch (e) {
      if (!(e instanceof TelegramError) || !e.gone) throw e;
      await this.store.patch(u.id, { blocked: 1 });
      return false;
    }
    if (id === null) return true;
    const mode = o.mode ?? "";
    const before = await this.store.swapScreen(u.id, id, mode);
    u.screen_id = id;
    u.mode = mode;
    if (before && before !== id) await this.retire(u, before);
    return true;
  }

  /** The person pressed a button under some other message: that one becomes the screen. */
  async adopt(u: User, messageId: number): Promise<void> {
    if (u.screen_id === messageId) return;
    const before = await this.store.swapScreen(u.id, messageId, u.mode);
    u.screen_id = messageId;
    if (before && before !== messageId) await this.retire(u, before);
  }

  /** Telegram lets bots delete only what is younger than 48 hours; older screens shrink to a line. */
  async retire(u: User, messageId: number): Promise<void> {
    try {
      await this.tg.call("deleteMessage", { chat_id: u.id, message_id: messageId });
    } catch {
      await this.tg
        .call("editMessageText", {
          chat_id: u.id,
          message_id: messageId,
          rich_message: { html: `<footer>${copy[u.lang].moved}</footer>` },
        })
        .catch(() => {});
    }
  }

  async drop(chatId: number, messageId: number): Promise<void> {
    await this.tg.call("deleteMessage", { chat_id: chatId, message_id: messageId }).catch(() => {});
  }
}
