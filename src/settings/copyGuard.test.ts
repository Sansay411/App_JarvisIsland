import { describe, expect, it } from "vitest";
import { FALLBACK_ROUTINES } from "../lib/workspace-ipc";
import workspaceIpcRaw from "../lib/workspace-ipc.ts?raw";
import routinesBarRaw from "../workspace/RoutinesBar.tsx?raw";

const settingsSources = import.meta.glob("./*.tsx", {
  query: "?raw",
  import: "default",
  eager: true,
}) as Record<string, string>;

const RAW_TOOL_IDS = [
  "selection_grab",
  "speak_aloud",
  "window_layout",
  "tasks_manage",
  "system_diagnostics",
  "mission_plan",
  "focus_session",
];

function stripComments(source: string): string {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/^\s*\/\/.*$/gm, "");
}

describe("settings and routine copy guard", () => {
  it("keeps hardcoded Windows paths, %USERPROFILE%, and OS names out of src/settings/*.tsx", () => {
    const entries = Object.entries(settingsSources);
    expect(entries.length).toBeGreaterThan(0);
    for (const [name, source] of entries) {
      const code = stripComments(source);
      expect(code, `${name} should use settingsPlatformCopy() instead of hardcoded Windows`).not.toMatch(/\bWindows\b/);
      expect(code, `${name} should not hardcode C:\\ paths`).not.toContain("C:\\");
      expect(code, `${name} should not hardcode %USERPROFILE%`).not.toContain("%USERPROFILE%");
      expect(code, `${name} should not hardcode диск C:`).not.toContain("диск C:");
    }
  });

  it("keeps engineering jargon and raw task status tooltips out of src/settings/*.tsx", () => {
    for (const [name, source] of Object.entries(settingsSources)) {
      const code = stripComments(source);
      expect(code, `${name} should not expose IAM role ai.speechkit-tts.user`).not.toContain("ai.speechkit-tts.user");
      expect(code, `${name} should not expose Streamable HTTP protocol jargon`).not.toContain("Streamable HTTP");
      expect(code, `${name} should not bind raw t.status directly to title`).not.toContain("title={t.status}");
    }
  });

  it("keeps visible routine labels free of raw tool IDs and Windows-only disk labels", () => {
    for (const routine of FALLBACK_ROUTINES) {
      const visibleFields = [routine.title, routine.subtitle, routine.displayText ?? ""];
      expect(routine.displayText?.trim().length, `${routine.id} must define a clean displayText`).toBeGreaterThan(0);
      for (const field of visibleFields) {
        expect(field).not.toContain("диск C:");
        for (const toolId of RAW_TOOL_IDS) {
          expect(field, `Visible field in ${routine.id} must not contain ${toolId}`).not.toContain(toolId);
        }
      }
    }

    const labelMatch = routinesBarRaw.match(/const SPEAK_SELECTION_LABEL\s*=\s*"([^"]+)"/);
    expect(labelMatch?.[1]).toBeTruthy();
    for (const toolId of RAW_TOOL_IDS) {
      expect(labelMatch?.[1]).not.toContain(toolId);
    }

    const workspaceIpcCode = stripComments(workspaceIpcRaw);
    expect(workspaceIpcCode).not.toContain("диск C:");
  });

  it("prevents known mixed vy/ты formality regressions in src/settings/*.tsx", () => {
    const forbidden = [
      /а твоя мышь остаётся/,
      /только по вашей команде/,
      /Без вашего согласия/,
      /Пока вы говорите с Джарвисом/,
      /Пока задаёте вопрос голосом/,
      /\{vy \? "Скажите" : "Скажи"\}[^.\n]*ты/,
      /\{vy \? "Скажите" : "Скажи"\}[^.\n]*установите/,
    ];
    for (const [name, source] of Object.entries(settingsSources)) {
      const code = stripComments(source);
      for (const pattern of forbidden) {
        expect(code, `${name} matched forbidden hardcoded formality pattern ${pattern}`).not.toMatch(pattern);
      }
    }
  });
});
