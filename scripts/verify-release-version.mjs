import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const MANIFEST_SPECS = [
  { file: "package.json", kind: "json" },
  { file: "src-tauri/tauri.conf.json", kind: "json" },
  { file: "src-tauri/Cargo.toml", kind: "cargo" },
  { file: "installer/Cargo.toml", kind: "cargo" },
];

/**
 * Extracts `version` strictly from the `[package]` table of a Cargo.toml file.
 * Returns `null` if `[package]` or its `version` key is not present.
 */
export function parseCargoPackageVersion(tomlContent) {
  let inPackage = false;
  for (const rawLine of tomlContent.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) {
      continue;
    }
    if (line.startsWith("[")) {
      inPackage = /^\[package\]\s*(?:#.*)?$/.test(line);
      continue;
    }
    if (!inPackage) {
      continue;
    }
    const match = line.match(/^version\s*=\s*(?:"([^"]+)"|'([^']+)')\s*(?:#.*)?$/);
    if (match) {
      const value = (match[1] ?? match[2] ?? "").trim();
      return value || null;
    }
  }
  return null;
}

/**
 * Extracts `version` from a JSON manifest (`package.json` or `tauri.conf.json`).
 * Returns `null` if missing or not a non-empty string.
 */
export function parseJsonVersion(jsonContent) {
  const parsed = JSON.parse(jsonContent);
  if (typeof parsed?.version !== "string") {
    return null;
  }
  const value = parsed.version.trim();
  return value || null;
}

/**
 * Checks whether CHANGELOG.md contains an exact `## <version>` heading line.
 * Supports LF and CRLF endings and avoids prefix matches (e.g. `## 0.13.0-beta.1`).
 */
export function hasChangelogHeading(changelogContent, version) {
  const expected = `## ${version}`;
  return changelogContent
    .split(/\r?\n/)
    .some((line) => line.trimEnd() === expected);
}

/**
 * Strips a single leading `v` from a Git tag name (matching `${GITHUB_REF_NAME#v}`).
 */
export function normalizeTag(tag) {
  return tag.replace(/^v/, "");
}

/**
 * Parses CLI arguments (`--tag <value>` or `--tag=<value>`).
 */
export function parseArgs(argv) {
  let tag = null;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--tag") {
      const next = argv[i + 1];
      if (next === undefined || next.startsWith("--")) {
        throw new Error("Missing value for --tag");
      }
      tag = next;
      i += 1;
    } else if (arg.startsWith("--tag=")) {
      const value = arg.slice("--tag=".length);
      if (!value) {
        throw new Error("Missing value for --tag");
      }
      tag = value;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return { tag };
}

/**
 * Verifies that all release manifests share the same version, and when `tag`
 * is provided, that the tag matches the manifest version and CHANGELOG.md
 * contains a matching `## <version>` heading.
 */
export function verifyReleaseVersion({ rootDir = process.cwd(), tag = null } = {}) {
  const errors = [];
  const manifests = [];

  for (const spec of MANIFEST_SPECS) {
    const fullPath = path.join(rootDir, spec.file);
    let content;
    try {
      content = fs.readFileSync(fullPath, "utf8");
    } catch (err) {
      manifests.push({ file: spec.file, version: null });
      errors.push(`Failed to read ${spec.file}: ${err.message}`);
      continue;
    }

    let version = null;
    try {
      version =
        spec.kind === "json"
          ? parseJsonVersion(content)
          : parseCargoPackageVersion(content);
    } catch (err) {
      manifests.push({ file: spec.file, version: null });
      errors.push(`Failed to parse ${spec.file}: ${err.message}`);
      continue;
    }

    manifests.push({ file: spec.file, version });
    if (!version) {
      errors.push(`Missing version in ${spec.file}`);
    }
  }

  const distinctVersions = new Set(
    manifests.map((m) => m.version).filter((v) => v !== null),
  );
  const allPresent = manifests.every((m) => m.version !== null);

  let syncedVersion = null;
  if (allPresent && distinctVersions.size === 1) {
    syncedVersion = manifests[0].version;
  } else if (distinctVersions.size > 1 || (!allPresent && distinctVersions.size >= 1)) {
    const details = manifests
      .map((m) => `  - ${m.file}: ${m.version ?? "<missing>"}`)
      .join("\n");
    errors.push(`Version mismatch across release manifests:\n${details}`);
  }

  if (tag !== null) {
    const tagVersion = normalizeTag(tag);
    if (!tagVersion) {
      errors.push(`Invalid tag "${tag}": version is empty after stripping leading "v"`);
    } else {
      if (syncedVersion !== null && tagVersion !== syncedVersion) {
        errors.push(
          `Tag "${tag}" (version ${tagVersion}) does not match manifest version ${syncedVersion}`,
        );
      } else if (syncedVersion === null) {
        const mismatched = manifests
          .filter((m) => m.version !== tagVersion)
          .map((m) => `  - ${m.file}: ${m.version ?? "<missing>"}`)
          .join("\n");
        if (mismatched) {
          errors.push(
            `Tag "${tag}" (version ${tagVersion}) does not match manifests:\n${mismatched}`,
          );
        }
      }

      const changelogPath = path.join(rootDir, "CHANGELOG.md");
      try {
        const changelog = fs.readFileSync(changelogPath, "utf8");
        if (!hasChangelogHeading(changelog, tagVersion)) {
          errors.push(`CHANGELOG.md is missing a "## ${tagVersion}" heading`);
        }
      } catch (err) {
        errors.push(`Failed to read CHANGELOG.md: ${err.message}`);
      }
    }
  }

  return {
    ok: errors.length === 0,
    version: syncedVersion,
    manifests,
    errors,
  };
}

export function main(argv = process.argv.slice(2), rootDir = process.cwd()) {
  let parsed;
  try {
    parsed = parseArgs(argv);
  } catch (err) {
    console.error(`Error: ${err.message}`);
    console.error("Usage: node scripts/verify-release-version.mjs [--tag <tag>]");
    return 1;
  }

  const result = verifyReleaseVersion({ rootDir, tag: parsed.tag });
  if (!result.ok) {
    for (const err of result.errors) {
      console.error(err);
    }
    return 1;
  }

  const summary =
    parsed.tag !== null
      ? `Release version ${result.version} verified across all manifests, tag "${parsed.tag}", and CHANGELOG.md.`
      : `Release version ${result.version} is in sync across all manifests.`;
  console.log(summary);
  return 0;
}

const isMain =
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMain) {
  process.exit(main());
}
