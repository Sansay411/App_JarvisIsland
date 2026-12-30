// The app for this computer, fast: `npm run app` builds an optimised
// jarvis.exe (only what changed is compiled again), `npm run app -- --install`
// also puts it in place of the installed one and starts it. The previous
// version stays next to it as jarvis.previous.exe.

import { execFileSync, spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, renameSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";

const install = process.argv.includes("--install");
const windows = process.platform === "win32";
const started = Date.now();

const cli = resolve("node_modules/@tauri-apps/cli/tauri.js");
const build = spawnSync(process.execPath, [cli, "build", "--no-bundle", "--", "--profile", "fast"], {
  stdio: "inherit",
});
if (build.status !== 0) process.exit(build.status ?? 1);

const built = resolve("src-tauri/target/fast", windows ? "jarvis.exe" : "jarvis");
console.log(`\nГотово за ${Math.round((Date.now() - started) / 1000)} с: ${built}`);
if (!install) process.exit(0);
if (!windows) {
  console.error("Установка поверх рабочей копии есть только для Windows.");
  process.exit(1);
}

const dir = join(process.env.LOCALAPPDATA ?? "", "Jarvis");
const target = join(dir, "jarvis.exe");
if (!existsSync(target)) {
  console.error(`Jarvis не найден в ${dir}. Сначала установите его обычным установщиком.`);
  process.exit(1);
}

// Only the installed copy is stopped; a development one keeps running.
execFileSync("powershell", [
  "-NoProfile",
  "-Command",
  `Get-Process jarvis -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq '${target.replaceAll("'", "''")}' } | ForEach-Object { Stop-Process -Id $_.Id -Force; [void]$_.WaitForExit(5000) }`,
]);
const previous = join(dir, "jarvis.previous.exe");
rmSync(previous, { force: true });
renameSync(target, previous);
try {
  copyFileSync(built, target);
} catch (error) {
  renameSync(previous, target);
  throw error;
}
spawn(target, [], { detached: true, stdio: "ignore", cwd: dir }).unref();
console.log("Новая версия установлена и запущена.");
