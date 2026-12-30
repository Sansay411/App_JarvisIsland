// Releases come from the same parser as the landing, so the site and the bot
// always agree. The list is kept in D1: a tap never waits for GitHub.
import { compareVersions, fromManifest, normalize, RELEASES_PAGE, REPO } from "../../site/next/lib/releases.mjs";
import type { Store } from "./store";

export { compareVersions, RELEASES_PAGE, REPO };

export type Platform = "windows" | "portable" | "mac-arm" | "mac-intel";
export interface ReleaseFile {
  name: string;
  url: string;
  size: number | null;
  sha256: string | null;
}
export interface Release {
  version: string;
  date: string | null;
  url: string;
  files: Partial<Record<Platform, ReleaseFile>>;
  notes: { title: string; items: { lead: string; text: string }[] }[];
}

const KEEP = 6;
const TTL = 60_000;
let memory: { at: number; list: Release[] } | null = null;

export async function readReleases(store: Store): Promise<Release[]> {
  if (memory && Date.now() - memory.at < TTL) return memory.list;
  const saved = await store.get("releases");
  if (!saved) return refreshReleases(store).catch(() => []);
  memory = { at: Date.now(), list: JSON.parse(saved) as Release[] };
  return memory.list;
}

/** GitHub first; its updater manifest when the API is out of quota. */
export async function refreshReleases(store: Store, fetcher: typeof fetch = (i, o) => fetch(i, o)): Promise<Release[]> {
  const saved = await store.get("releases");
  const known = saved ? (JSON.parse(saved) as Release[]) : [];
  const get = async (url: string, headers: Record<string, string>) => {
    const res = await fetcher(url, { headers, signal: AbortSignal.timeout(8000) });
    if (!res.ok) throw new Error(`${res.status} from ${new URL(url).host}`);
    return res.json();
  };
  let list: Release[];
  try {
    const raw = (await get(`https://api.github.com/repos/${REPO}/releases?per_page=15`, {
      accept: "application/vnd.github+json",
      "user-agent": "jarvis-bot",
    })) as unknown[];
    list = raw.map((r) => normalize(r) as Release | null).filter((r): r is Release => r !== null);
    list.sort((a, b) => compareVersions(b.version, a.version));
    list = list.slice(0, KEEP);
    if (!list.length) throw new Error("no published releases");
  } catch (e) {
    console.warn("releases:", e instanceof Error ? e.message : e);
    const latest = fromManifest(await get(`${RELEASES_PAGE}/latest/download/latest.json`, {})) as Release;
    // The manifest knows less, so a version we already have stays as it is.
    list = known.some((r) => r.version === latest.version) ? known : [latest, ...known].slice(0, KEEP);
  }
  const next = JSON.stringify(list);
  if (next !== saved) await store.set("releases", next);
  memory = { at: Date.now(), list };
  return list;
}

export function forgetReleases(): void {
  memory = null;
}
