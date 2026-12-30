// Light or dark for the settings (`appearance.theme`). The island and the chat
// are always black.

import { useSyncExternalStore } from "react";

export type ThemeChoice = "system" | "light" | "dark";
export type SurfaceTheme = "light" | "dark";

export function normalizeTheme(value: unknown): ThemeChoice {
  return value === "light" || value === "dark" ? value : "system";
}

export function resolveTheme(choice: ThemeChoice, systemDark: boolean): SurfaceTheme {
  return choice === "system" ? (systemDark ? "dark" : "light") : choice;
}

const dark = () => (typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)") : null);

function subscribe(changed: () => void) {
  const query = dark();
  query?.addEventListener("change", changed);
  return () => query?.removeEventListener("change", changed);
}

export function useSurfaceTheme(choice: ThemeChoice): SurfaceTheme {
  const systemDark = useSyncExternalStore(
    subscribe,
    () => dark()?.matches ?? false,
    () => false,
  );
  return resolveTheme(choice, systemDark);
}
