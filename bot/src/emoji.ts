// The bot's own animated emoji. Screens name them (`em("bell")`), the sticker
// set gives the ids, and where Telegram does not allow them they vanish.
import list from "./emoji.json";
import type { Store } from "./store";
import type { Telegram } from "./telegram";
import type { Button } from "./ui";

export type Emoji = keyof typeof list;
export const EMOJI = Object.keys(list) as Emoji[];
export type Ids = Partial<Record<Emoji, string>>;

/** An emoji with the space that follows it. */
export const em = (name: Emoji): string => `<tg-emoji emoji-id="${name}">${list[name]}</tg-emoji> `;
const TAG = /<tg-emoji emoji-id="(\w+)">([^<]*)<\/tg-emoji> /g;

export const withEmoji = (html: string, ids: Ids | null): string =>
  html.replace(TAG, (_all, name: Emoji, char: string) => {
    const id = ids?.[name];
    return id ? `<tg-emoji emoji-id="${id}">${char}</tg-emoji> ` : "";
  });

/** Icons of buttons, by what the button does; `icon` on a button wins. */
const ICONS: [RegExp, Emoji][] = [
  [/^home$/, "bee"],
  [/^dl$/, "down"],
  [/^sk:fast/, "timer"],
  [/^sk:screen/, "window"],
  [/^sk:day/, "calendar"],
  [/^sk:more/, "gear"],
  [/^news/, "horn"],
  [/^help$/, "book"],
  [/^fb$/, "mail"],
  [/^fb:bug/, "wrench"],
  [/^fb:idea/, "bulb"],
  [/^fb:question/, "ask"],
  [/^fb:love/, "heart"],
  [/^os:/, "laptop"],
  [/^(send:|cast!$)/, "plane"],
  [/^tks$/, "list"],
  [/^(tk:|human$)/, "chat"],
  [/^(ok:|close:)/, "check"],
  [/^ask$/, "voice"],
  [/^set$/, "tune"],
  [/^sub:/, "bell"],
  [/^adm$/, "chart"],
  [/^(inbox$|open:)/, "mail"],
  [/^cast$/, "horn"],
  [/\/releases\/download\//, "box"],
  [/t\.me\//, "horn"],
  [/PRIVACY/, "book"],
  [/github\.com/, "window"],
];

export function withIcons(keys: Button[][], ids: Ids | null): Button[][] {
  return keys.map((row) =>
    row.map(({ icon, ...button }) => {
      const does = String(button.callback_data ?? button.url ?? "");
      const name = (icon as Emoji | undefined) ?? ICONS.find(([re]) => re.test(does))?.[1];
      const id = name && ids?.[name];
      return id ? { ...button, icon_custom_emoji_id: id } : button;
    }),
  );
}

const HOUR = 3600_000;
const KEY = "emoji";
/** A new set is made when this name changes: bump it after redrawing. */
const SET = "jarvis";

let known: { ids: Ids | null; until: number } | null = null;
export function forgetEmoji(): void {
  known = null;
}

/** Ids to paint with, or null while the set does not exist or is not allowed. */
export async function emojiIds(store: Store): Promise<Ids | null> {
  if (known && known.until > Date.now()) return known.ids;
  const saved = await store.get(`${KEY}:${SET}`);
  known = { ids: saved ? (JSON.parse(saved) as Ids) : null, until: Date.now() + (saved ? HOUR : 15_000) };
  return known.ids;
}

/** Creates the set in the author's name; does nothing when it is already there. */
export async function ensureEmoji(
  tg: Telegram,
  store: Store,
  o: { owner: number; username: string; file: (path: string) => Promise<Blob> },
): Promise<boolean> {
  if (await store.get(`${KEY}:${SET}`)) return false;
  const name = `${SET}_by_${o.username}`;
  const read = () => tg.call<{ stickers: { custom_emoji_id?: string }[] }>("getStickerSet", { name });
  let set = await read().catch(() => null);
  if (!set) {
    const files = await Promise.all(EMOJI.map(async (n) => [n, await o.file(`/emoji/${n}.webm`)] as const));
    const create = (char: (n: Emoji) => string) =>
      tg.upload(
        "createNewStickerSet",
        {
          user_id: o.owner,
          name,
          title: "Jarvis",
          sticker_type: "custom_emoji",
          stickers: EMOJI.map((n) => ({
            sticker: `attach://${n}`,
            format: "video",
            emoji_list: [char(n)],
            keywords: ["jarvis", n],
          })),
        },
        files,
      );
    await create((n) => list[n]).catch((e) => {
      if (!/EMOJI/i.test(String(e))) throw e;
      return create(() => "⭐");
    });
    set = await read();
  }
  const ids: Ids = {};
  for (const [i, n] of EMOJI.entries()) {
    const id = set.stickers[i]?.custom_emoji_id;
    if (id) ids[n] = id;
  }
  await store.set(`${KEY}:${SET}`, JSON.stringify(ids));
  known = null;
  return true;
}
