// Local preview with the same routes as on Vercel: node dev.mjs [port]
// Restart it after editing src/.
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, normalize } from "node:path";
import { fileURLToPath } from "node:url";
import { GET as download } from "./api/download.js";
import { GET as releases } from "./api/releases.js";
import { build } from "./build.mjs";

const port = Number(process.argv[2] ?? 4173);
const types = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".jpg": "image/jpeg", ".webp": "image/webp", ".woff2": "font/woff2", ".txt": "text/plain", ".xml": "text/xml" };
const { headers } = JSON.parse(await readFile(new URL("vercel.json", import.meta.url), "utf8"));
const common = Object.fromEntries(headers[0].headers.map((h) => [h.key, h.value]));

await build();
createServer(async (req, res) => {
  const url = new URL(req.url, `http://localhost:${port}`);
  let reply;
  if (url.pathname === "/api/releases") reply = await releases();
  else if (url.pathname.startsWith("/download/")) {
    reply = await download(new Request(`${url.origin}/api/download?platform=${url.pathname.slice(10)}`));
  }
  if (reply) {
    res.writeHead(reply.status, Object.fromEntries(reply.headers)).end(await reply.text());
    return;
  }
  const path = normalize(url.pathname.endsWith("/") ? `${url.pathname}index.html` : url.pathname);
  try {
    const body = await readFile(fileURLToPath(new URL("dist", import.meta.url)) + path);
    res.writeHead(200, { ...common, "content-type": types[extname(path)] ?? "application/octet-stream" }).end(body);
  } catch {
    res.writeHead(404).end("Not found");
  }
}).listen(port, "127.0.0.1", () => console.log(`http://localhost:${port}`));
