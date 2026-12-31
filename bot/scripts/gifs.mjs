// Puts composed animations into public/gif under names with a content hash and
// records the hashes in src/gifs.json: node scripts/gifs.mjs <folder with *.mp4>
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const from = process.argv[2];
const map = new URL("../src/gifs.json", import.meta.url);
const to = new URL("../public/gif/", import.meta.url);
const gifs = JSON.parse(readFileSync(map, "utf8"));
if (!from || !existsSync(from)) throw new Error("usage: node scripts/gifs.mjs <folder with scene.mp4 files>");
mkdirSync(to, { recursive: true });
for (const scene of Object.keys(gifs)) {
  const file = join(from, `${scene}.mp4`);
  if (!existsSync(file)) {
    console.log(`skip ${scene}: not composed`);
    continue;
  }
  const bytes = readFileSync(file);
  const hash = createHash("sha256").update(bytes).digest("hex").slice(0, 8);
  for (const old of readdirSync(to))
    if (old.startsWith(`${scene}-`) && old !== `${scene}-${hash}.mp4`) rmSync(new URL(old, to));
  copyFileSync(file, new URL(`${scene}-${hash}.mp4`, to));
  gifs[scene] = hash;
  console.log(`${scene}-${hash} ${Math.round(bytes.length / 1024)} KB`);
}
writeFileSync(map, `${JSON.stringify(gifs, null, 2)}\n`);
