// Builds dist/: two static pages (RU and EN) with the current release already in the HTML.
//   node build.mjs             build, taking releases from GitHub
//   node build.mjs --snapshot  also save them to data/releases.json (used when GitHub is down)
import { createHash } from "node:crypto";
import { cp, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { loadReleases } from "./lib/releases.mjs";
import { copy } from "./src/copy.js";
import { page } from "./src/page.js";

const at = (p) => fileURLToPath(new URL(p, import.meta.url));
const SNAPSHOT = at("data/releases.json");

async function releases() {
  try {
    const list = await loadReleases({ token: process.env.GITHUB_TOKEN });
    if (process.argv.includes("--snapshot")) await writeFile(SNAPSHOT, `${JSON.stringify(list, null, 2)}\n`);
    return list;
  } catch (error) {
    console.warn("Using the saved releases:", error.message);
    return JSON.parse(await readFile(SNAPSHOT, "utf8"));
  }
}

export async function build() {
  const list = await releases();
  await rm(at("dist"), { recursive: true, force: true });
  await mkdir(at("dist/assets"), { recursive: true });
  await mkdir(at("dist/en"), { recursive: true });

  // Dependencies first: a file is rewritten to the hashed names of what it refers to.
  const assets = {};
  for (const path of [
    "fonts/display.woff2",
    "fonts/onest-cyrillic.woff2",
    "fonts/onest-latin.woff2",
    "icon.svg",
    "share-ru.jpg",
    "share-en.jpg",
    "tokens.css",
    "styles.css",
    "release-view.js",
    "film.js",
    "scroll.js",
    "app.js",
  ]) {
    let body = await readFile(at(`src/${path}`));
    if (/\.(css|js)$/.test(path)) {
      let text = body.toString();
      for (const [name, url] of Object.entries(assets)) {
        text = text.replaceAll(`"./${name}"`, `"${url}"`).replaceAll(`"./fonts/${name}"`, `"${url}"`);
      }
      if (/(from|import|url\()\s*"\.\//.test(text)) throw new Error(`Unresolved reference in ${path}`);
      body = Buffer.from(text);
    }
    const name = path.split("/").pop();
    const hash = createHash("sha256").update(body).digest("hex").slice(0, 10);
    assets[name] = `/assets/${name.replace(".", `.${hash}.`)}`;
    await writeFile(at(`dist${assets[name]}`), body);
  }

  // Renders keep their names inside a folder named after its content.
  for (const folder of ["film", "art"]) {
    const sum = createHash("sha256");
    for (const file of (await readdir(at(`src/${folder}`), { recursive: true })).sort()) {
      if (file.endsWith(".webp")) sum.update(file).update(await readFile(at(`src/${folder}/${file}`)));
    }
    assets[folder] = `/assets/${folder}-${sum.digest("hex").slice(0, 10)}`;
    await cp(at(`src/${folder}`), at(`dist${assets[folder]}`), { recursive: true });
  }

  await writeFile(at("dist/index.html"), page({ t: copy.ru, lang: "ru", releases: list, assets }));
  await writeFile(at("dist/en/index.html"), page({ t: copy.en, lang: "en", releases: list, assets }));
  const site = "https://jarvis-island-next.vercel.app";
  await writeFile(at("dist/robots.txt"), `User-agent: *\nAllow: /\nSitemap: ${site}/sitemap.xml\n`);
  await writeFile(
    at("dist/sitemap.xml"),
    `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9"><url><loc>${site}/</loc></url><url><loc>${site}/en/</loc></url></urlset>\n`,
  );
  console.log(`Built with Jarvis ${list[0].version}, ${list.length} releases`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) await build();
