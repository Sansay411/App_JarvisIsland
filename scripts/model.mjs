// The trained offline model, straight from GitHub Packages into Ollama:
// `npm run model`. Nothing but the finished model stays on this computer: the
// download is checked, handed to Ollama and removed. The model that was there
// stays as jarvis-gemma-previous. `npm run model -- 2027-01-02` takes the one
// of that day.
//
// A private package needs the right to read packages once:
// `gh auth refresh -h github.com -s read:packages`.

import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createWriteStream, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { Transform } from "node:stream";
import { pipeline } from "node:stream/promises";
import { fileURLToPath } from "node:url";

const IMAGE = "sansay411/jarvis-gemma";
const NAME = "jarvis-gemma";
export const MODELFILE = "FROM ./model.gguf\nRENDERER gemma4\nPARSER gemma4\nPARAMETER num_ctx 16384\n";

/** The model among the layers of a manifest. */
export function modelLayer(manifest) {
  const layers = manifest?.layers ?? [];
  const layer = layers.find((l) => l.annotations?.["org.opencontainers.image.title"]?.endsWith(".gguf"));
  if (!layer || !/^sha256:[0-9a-f]{64}$/.test(layer.digest)) throw new Error("В пакете нет файла модели.");
  return { digest: layer.digest, size: layer.size };
}

/** The manifest and the headers it was given for. The registry hands a token to
 * anybody and refuses only the package itself, so an open package is tried
 * first, then the same with the owner's GitHub sign-in. */
async function look(tag) {
  const own = spawnSync("gh", ["auth", "token"], { encoding: "utf8" }).stdout?.trim();
  let status = 0;
  for (const secret of [undefined, own]) {
    if (status && !secret) break;
    const basic = secret && { authorization: `Basic ${Buffer.from(`x:${secret}`).toString("base64")}` };
    const pass = await fetch(`https://ghcr.io/token?service=ghcr.io&scope=repository:${IMAGE}:pull`, { headers: { ...basic } });
    status = pass.status;
    if (!pass.ok) continue;
    const headers = { authorization: `Bearer ${(await pass.json()).token}`, accept: "application/vnd.oci.image.manifest.v1+json" };
    const found = await fetch(`https://ghcr.io/v2/${IMAGE}/manifests/${tag}`, { headers });
    if (found.ok) return { headers, manifest: await found.json() };
    status = found.status;
  }
  throw new Error(
    `Модель «${tag}» не найдена (ответ ${status}). Она ещё не выложена, или нет доступа. Доступ даёт команда: gh auth refresh -h github.com -s read:packages`,
  );
}

async function main(tag) {
  const { headers, manifest } = await look(tag);
  const { digest, size } = modelLayer(manifest);

  const dir = mkdtempSync(join(tmpdir(), "jarvis-model-"));
  try {
    const blob = await fetch(`https://ghcr.io/v2/${IMAGE}/blobs/${digest}`, { headers });
    if (!blob.ok || !blob.body) throw new Error(`Файл модели не скачался: ответ ${blob.status}`);
    const hash = createHash("sha256");
    let got = 0;
    let shown = -1;
    const count = new Transform({
      transform(chunk, _, done) {
        hash.update(chunk);
        got += chunk.length;
        const percent = Math.floor((got / size) * 100);
        if (percent !== shown && process.stdout.isTTY) process.stdout.write(`\rСкачано ${percent} %`);
        shown = percent;
        done(null, chunk);
      },
    });
    await pipeline(blob.body, count, createWriteStream(join(dir, "model.gguf")));
    if (`sha256:${hash.digest("hex")}` !== digest) throw new Error("Файл модели скачался с ошибкой, попробуйте ещё раз.");

    writeFileSync(join(dir, "Modelfile"), MODELFILE);
    // There may be no earlier one.
    spawnSync("ollama", ["cp", NAME, `${NAME}-previous`], { stdio: "ignore" });
    execFileSync("ollama", ["create", NAME, "-f", "Modelfile"], { cwd: dir, stdio: "inherit" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  console.log(`\nГотово: в Ollama новая ${NAME}, прежняя осталась как ${NAME}-previous.`);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await main(process.argv[2] ?? "latest").catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
}
