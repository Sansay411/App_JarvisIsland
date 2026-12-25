import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, describe, expect, it } from "vitest";
import {
  hasChangelogHeading,
  normalizeTag,
  parseArgs,
  parseCargoPackageVersion,
  verifyReleaseVersion,
} from "./verify-release-version.mjs";

const scriptPath = fileURLToPath(
  new URL("./verify-release-version.mjs", import.meta.url),
);

const tempDirs = [];

function createFixture({
  packageVersion = "0.13.0",
  tauriVersion = "0.13.0",
  srcTauriCargoVersion = "0.13.0",
  installerCargoVersion = "0.13.0",
  changelog = "# Changelog\n\n## Unreleased\n\n## 0.13.0\n\n- Notes\n",
  eol = "\n",
} = {}) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "jarvis-release-check-"));
  tempDirs.push(dir);

  fs.mkdirSync(path.join(dir, "src-tauri"), { recursive: true });
  fs.mkdirSync(path.join(dir, "installer"), { recursive: true });

  fs.writeFileSync(
    path.join(dir, "package.json"),
    JSON.stringify({ name: "jarvis", version: packageVersion }, null, 2) + eol,
  );
  fs.writeFileSync(
    path.join(dir, "src-tauri/tauri.conf.json"),
    JSON.stringify({ productName: "Jarvis", version: tauriVersion }, null, 2) + eol,
  );
  fs.writeFileSync(
    path.join(dir, "src-tauri/Cargo.toml"),
    [
      "[package]",
      'name = "jarvis"',
      `version = "${srcTauriCargoVersion}"`,
      "",
      "[dependencies]",
      'serde = { version = "1" }',
    ].join(eol) + eol,
  );
  fs.writeFileSync(
    path.join(dir, "installer/Cargo.toml"),
    [
      "[package]",
      'name = "jarvis-setup"',
      `version = "${installerCargoVersion}"`,
      "",
      "[dependencies]",
      'serde_json = "1"',
    ].join(eol) + eol,
  );
  if (changelog !== null) {
    fs.writeFileSync(path.join(dir, "CHANGELOG.md"), changelog);
  }
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

describe("parseCargoPackageVersion", () => {
  it("extracts version strictly from [package] and ignores dependency versions", () => {
    const toml = [
      "[dependencies]",
      'foo = { version = "9.9.9" }',
      'version = "8.8.8"',
      "",
      "[package] # main crate",
      'name = "jarvis"',
      'version = "0.13.0" # current release',
      "",
      "[package.metadata]",
      'version = "7.7.7"',
    ].join("\r\n");

    expect(parseCargoPackageVersion(toml)).toBe("0.13.0");
  });

  it("supports single-quoted version strings", () => {
    const toml = "[package]\nname = 'jarvis'\nversion = '0.14.0-rc.1'\n";
    expect(parseCargoPackageVersion(toml)).toBe("0.14.0-rc.1");
  });

  it("returns null when [package] has no version", () => {
    const toml = '[package]\nname = "jarvis"\n\n[dependencies]\nversion = "1.0.0"\n';
    expect(parseCargoPackageVersion(toml)).toBeNull();
  });
});

describe("hasChangelogHeading", () => {
  it("matches exact headings with LF and CRLF endings", () => {
    expect(hasChangelogHeading("# Changelog\n\n## 0.13.0\n- Item\n", "0.13.0")).toBe(true);
    expect(hasChangelogHeading("# Changelog\r\n\r\n## 0.13.0\r\n- Item\r\n", "0.13.0")).toBe(true);
  });

  it("does not match prefix or deeper heading levels", () => {
    const changelog = "# Changelog\n\n## 0.13.0-beta.1\n\n### 0.13.0\n";
    expect(hasChangelogHeading(changelog, "0.13.0")).toBe(false);
  });
});

describe("parseArgs & normalizeTag", () => {
  it("parses --tag forms and strips a single leading v", () => {
    expect(parseArgs([])).toEqual({ tag: null });
    expect(parseArgs(["--tag", "v0.13.0"])).toEqual({ tag: "v0.13.0" });
    expect(parseArgs(["--tag=v0.13.0"])).toEqual({ tag: "v0.13.0" });
    expect(normalizeTag("v0.13.0")).toBe("0.13.0");
    expect(normalizeTag("0.13.0")).toBe("0.13.0");
    expect(() => parseArgs(["--tag"])).toThrow(/Missing value/);
    expect(() => parseArgs(["--unknown"])).toThrow(/Unknown argument/);
  });
});

describe("verifyReleaseVersion", () => {
  it("passes when all manifests, tag, and CHANGELOG.md match", () => {
    const rootDir = createFixture({ eol: "\r\n", changelog: "# Changelog\r\n\r\n## 0.13.0\r\n" });
    const result = verifyReleaseVersion({ rootDir, tag: "v0.13.0" });

    expect(result.ok).toBe(true);
    expect(result.version).toBe("0.13.0");
    expect(result.errors).toEqual([]);
  });

  it("passes in tagless mode when manifests are synced even without a matching CHANGELOG.md heading", () => {
    const rootDir = createFixture({ changelog: "# Changelog\n\n## Unreleased\n" });
    const result = verifyReleaseVersion({ rootDir });

    expect(result.ok).toBe(true);
    expect(result.version).toBe("0.13.0");
    expect(result.errors).toEqual([]);
  });

  it("fails and lists all manifest files when versions differ", () => {
    const rootDir = createFixture({
      packageVersion: "0.13.0",
      tauriVersion: "0.12.0",
      srcTauriCargoVersion: "0.13.0",
      installerCargoVersion: "0.11.0",
    });
    const result = verifyReleaseVersion({ rootDir });

    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toContain("package.json: 0.13.0");
    expect(result.errors.join("\n")).toContain("src-tauri/tauri.conf.json: 0.12.0");
    expect(result.errors.join("\n")).toContain("src-tauri/Cargo.toml: 0.13.0");
    expect(result.errors.join("\n")).toContain("installer/Cargo.toml: 0.11.0");
  });

  it("fails when --tag does not match the synced manifest version", () => {
    const rootDir = createFixture({
      changelog: "# Changelog\n\n## 0.14.0\n\n## 0.13.0\n",
    });
    const result = verifyReleaseVersion({ rootDir, tag: "v0.14.0" });

    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toContain('Tag "v0.14.0" (version 0.14.0)');
    expect(result.errors.join("\n")).toContain("0.13.0");
  });

  it("fails when --tag is set and CHANGELOG.md is missing the exact heading", () => {
    const rootDir = createFixture({
      changelog: "# Changelog\n\n## 0.13.0-beta.1\n\n- Pre-release\n",
    });
    const result = verifyReleaseVersion({ rootDir, tag: "v0.13.0" });

    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toContain('CHANGELOG.md is missing a "## 0.13.0" heading');
  });

  it("exits 0 on success and non-zero on failure when invoked via CLI", () => {
    const okDir = createFixture();
    const stdout = execFileSync(process.execPath, [scriptPath, "--tag", "v0.13.0"], {
      cwd: okDir,
      encoding: "utf8",
    });
    expect(stdout).toContain("0.13.0");

    const badDir = createFixture({ installerCargoVersion: "0.12.0" });
    let exitCode = 0;
    let stderr = "";
    try {
      execFileSync(process.execPath, [scriptPath], {
        cwd: badDir,
        encoding: "utf8",
        stdio: ["ignore", "pipe", "pipe"],
      });
    } catch (err) {
      exitCode = err.status;
      stderr = err.stderr;
    }
    expect(exitCode).toBe(1);
    expect(stderr).toContain("installer/Cargo.toml: 0.12.0");
  });
});
