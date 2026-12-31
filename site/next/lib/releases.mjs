// Where the landing learns about releases. Used by the build (static HTML),
// by /api/releases and by /download/:platform, so all three always agree.
export const REPO = "Sansay411/App_JarvisIsland";
export const RELEASES_PAGE = `https://github.com/${REPO}/releases`;
export const PLATFORMS = ["windows", "portable", "mac-arm", "mac-intel"];

const MATCH = {
  windows: /^Jarvis-[\d.]+-Setup\.exe$/i,
  portable: /portable\.exe$/i,
  "mac-arm": /(aarch64|arm64)\.dmg$/i,
  "mac-intel": /(x64|x86_64)\.dmg$/i,
};
const DOWNLOAD = `${RELEASES_PAGE}/download/`;

/** Release notes markdown -> [{ title, items: [{ lead, text }] }], plain text only. */
export function parseNotes(markdown = "") {
  const plain = (s) =>
    s
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/[*`]+/g, "")
      .replace(/<[^>]+>/g, "")
      .replace(/\s*[—–]\s*/g, " - ")
      .trim();
  const sections = [];
  // Checksums and provenance are appended by the release workflow after the notes.
  for (const line of markdown.split(/<details>|\*\*Verify build provenance/)[0].split(/\r?\n/)) {
    const heading = line.match(/^#{2,4}\s+(.+)/);
    const bullet = line.match(/^[-*]\s+(.+)/);
    if (heading) sections.push({ title: plain(heading[1]), items: [] });
    else if (bullet) {
      if (!sections.length) sections.push({ title: "", items: [] });
      const [, lead = "", text] = bullet[1].match(/^(?:\*\*(.+?)\*\*)?\s*(.*)$/);
      sections.at(-1).items.push({ lead: plain(lead), text: plain(text) });
    }
  }
  return sections.filter((s) => s.items.length);
}

/** One GitHub API release -> what the page needs, or null while it is not downloadable yet. */
export function normalize(raw) {
  if (!raw || raw.draft || raw.prerelease) return null;
  const files = {};
  for (const platform of PLATFORMS) {
    const asset = raw.assets?.find((a) => MATCH[platform].test(a.name) && (a.state ?? "uploaded") === "uploaded");
    if (!asset?.browser_download_url?.startsWith(DOWNLOAD)) continue;
    files[platform] = {
      name: asset.name,
      url: asset.browser_download_url,
      size: asset.size,
      sha256: /^sha256:([0-9a-f]{64})$/.exec(asset.digest ?? "")?.[1] ?? null,
    };
  }
  // The workflow publishes first and uploads after: skip a release without its installer.
  if (!files.windows) return null;
  return {
    version: raw.tag_name.replace(/^v/, ""),
    date: raw.published_at,
    url: raw.html_url,
    files,
    notes: parseNotes(raw.body ?? ""),
  };
}

/** The updater manifest, a plain file with no API rate limit. File sizes are unknown there. */
export function fromManifest(manifest) {
  const version = String(manifest?.version ?? "").replace(/^v/, "");
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error("Unexpected latest.json");
  const file = (name) => ({ name, url: `${DOWNLOAD}v${version}/${name}`, size: null, sha256: null });
  return {
    version,
    date: manifest.pub_date ?? null,
    url: `${RELEASES_PAGE}/tag/v${version}`,
    files: {
      windows: file(`Jarvis-${version}-Setup.exe`),
      portable: file("jarvis-portable.exe"),
      "mac-arm": file(`Jarvis_${version}_aarch64.dmg`),
      "mac-intel": file(`Jarvis_${version}_x64.dmg`),
    },
    notes: parseNotes(manifest.notes ?? ""),
  };
}

export function compareVersions(a, b) {
  const [x, y] = [a, b].map((v) => v.split(".").map(Number));
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}

async function get(fetcher, url, headers) {
  const res = await fetcher(url, { headers, signal: AbortSignal.timeout(5000) });
  if (!res.ok) throw new Error(`${res.status} from ${new URL(url).host}`);
  return res.json();
}

/** Newest first. GitHub API, then the updater manifest; throws when both are down. */
export async function loadReleases({ token, fetcher = fetch, limit = 5 } = {}) {
  try {
    const headers = { accept: "application/vnd.github+json", "user-agent": "jarvis-landing" };
    if (token) headers.authorization = `Bearer ${token}`;
    const raw = await get(fetcher, `https://api.github.com/repos/${REPO}/releases?per_page=15`, headers);
    const list = raw.map(normalize).filter(Boolean);
    list.sort((a, b) => compareVersions(b.version, a.version));
    // Only the newest release shows its notes; earlier ones need just the section titles.
    if (list.length) {
      return list
        .slice(0, limit)
        .map((r, i) => (i ? { ...r, notes: r.notes.map(({ title }) => ({ title, items: [] })) } : r));
    }
    throw new Error("No published releases");
  } catch (error) {
    console.warn("GitHub API:", error.message);
    return [fromManifest(await get(fetcher, `${RELEASES_PAGE}/latest/download/latest.json`, {}))];
  }
}
