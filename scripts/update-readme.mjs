// Rewrites the release blocks of README.md and README.ru.md from the GitHub
// releases, so the version, download links and "what's new" never go stale.
// Run by .github/workflows/readme.yml; by hand: node scripts/update-readme.mjs
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";

const REPO = process.env.GITHUB_REPOSITORY ?? "Sansay411/App_JarvisIsland";

const PLATFORMS = [
  { match: /-Setup\.exe$/, en: "Windows 10/11, installer", ru: "Windows 10/11, установщик" },
  { match: /^jarvis-portable\.exe$/, en: "Windows, portable", ru: "Windows, без установки" },
  { match: /_aarch64\.dmg$/, en: "macOS, Apple Silicon", ru: "macOS, Apple Silicon" },
  { match: /_x64\.dmg$/, en: "macOS, Intel", ru: "macOS, Intel" },
];

const TEXT = {
  en: {
    head: ["Platform", "Download", "Size"],
    released: (v, d) => `Latest release: **${v}**, ${d}`,
    sums: "Checksums",
    all: "All releases",
    notes: "Full notes",
    earlier: "Earlier releases",
  },
  ru: {
    head: ["Платформа", "Скачать", "Размер"],
    released: (v, d) => `Последний релиз: **${v}**, ${d}`,
    sums: "Контрольные суммы",
    all: "Все релизы",
    notes: "Полное описание",
    earlier: "Предыдущие релизы",
  },
};

const day = (iso, lang) =>
  new Intl.DateTimeFormat(lang === "ru" ? "ru-RU" : "en-GB", {
    day: "numeric",
    month: "long",
    year: "numeric",
    timeZone: "UTC",
  }).format(new Date(iso));

const size = (bytes, lang) => {
  const mb = (bytes / 1024 / 1024).toFixed(1);
  return lang === "ru" ? `${mb.replace(".", ",")} МБ` : `${mb} MB`;
};

/** Published, stable releases, newest first. */
export const stable = (releases) =>
  releases
    .filter((r) => !r.draft && !r.prerelease)
    .sort((a, b) => b.published_at.localeCompare(a.published_at));

/** The headline changes of a release: each bold lead with its first sentence. */
export function highlights(body, limit = 4) {
  return [...(body ?? "").matchAll(/^[-*] \*\*(.+?)\*\*[ \t]*(.*)$/gm)].slice(0, limit).map((m) => {
    const lead = `**${m[1].replace(/[.:]$/, "")}**`;
    const first = m[2].trim().match(/^.*?[.!?](?=\s|$)/)?.[0] ?? m[2].trim();
    return first ? `${lead}: ${first}` : lead;
  });
}

export function downloads(release, lang) {
  const t = TEXT[lang];
  const rows = PLATFORMS.flatMap((p) => {
    const asset = release.assets.find((a) => p.match.test(a.name));
    return asset ? [`| ${p[lang]} | [${asset.name}](${asset.browser_download_url}) | ${size(asset.size, lang)} |`] : [];
  });
  const sums = release.assets.find((a) => a.name === "SHA256SUMS.txt");
  const links = [
    sums && `[${t.sums}](${sums.browser_download_url})`,
    `[${t.all}](https://github.com/${REPO}/releases)`,
  ].filter(Boolean);
  return [
    t.released(release.tag_name, day(release.published_at, lang)),
    "",
    `| ${t.head.join(" | ")} |`,
    "|---|---|---|",
    ...rows,
    "",
    links.join(" · "),
  ].join("\n");
}

export function news(releases, lang) {
  const t = TEXT[lang];
  const [latest, ...rest] = releases;
  const line = (r) => `- [**${r.tag_name}**](${r.html_url}), ${day(r.published_at, lang)}`;
  // Release notes are written in Russian, so only that README quotes them.
  const points = lang === "ru" ? highlights(latest.body).map((h) => `- ${h}`) : [];
  const out = [`**${latest.tag_name}** · ${day(latest.published_at, lang)} · [${t.notes}](${latest.html_url})`];
  if (points.length) out.push("", ...points);
  if (rest.length) {
    out.push("", "<details>", `<summary>${t.earlier}</summary>`, "", ...rest.slice(0, 5).map(line), "", "</details>");
  }
  return out.join("\n");
}

export function replaceBlock(text, name, content) {
  const start = `<!-- ${name}:start -->`;
  const end = `<!-- ${name}:end -->`;
  const a = text.indexOf(start);
  const b = text.indexOf(end);
  if (a < 0 || b < a) throw new Error(`README has no ${name} block`);
  return `${text.slice(0, a + start.length)}\n${content}\n${text.slice(b)}`;
}

export function render(text, releases, lang) {
  const list = stable(releases);
  if (!list.length) return text;
  return replaceBlock(replaceBlock(text, "downloads", downloads(list[0], lang)), "news", news(list, lang));
}

async function main() {
  const token = process.env.GITHUB_TOKEN;
  const res = await fetch(`https://api.github.com/repos/${REPO}/releases?per_page=20`, {
    headers: {
      accept: "application/vnd.github+json",
      "user-agent": "readme-updater",
      ...(token && { authorization: `Bearer ${token}` }),
    },
  });
  if (!res.ok) throw new Error(`GitHub releases: HTTP ${res.status}`);
  const releases = await res.json();
  for (const [file, lang] of [["README.md", "en"], ["README.ru.md", "ru"]]) {
    const path = fileURLToPath(new URL(`../${file}`, import.meta.url));
    writeFileSync(path, render(readFileSync(path, "utf8"), releases, lang));
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main();
