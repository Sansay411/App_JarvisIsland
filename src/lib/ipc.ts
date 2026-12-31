// Typed wrappers over Tauri commands and events. The rest of the UI never
// calls `invoke`/`listen` with raw strings, and standalone Vite browser
// previews degrade cleanly without throwing when Tauri internals are absent.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Section as SettingsSection } from "../settings/settingsNavigation";
import type {
  ActivityHeatmap,
  AppErrorPayload,
  ArtworkEvent,
  AudioState,
  BtDevice,
  Desk,
  DisplayBrightness,
  FocusState,
  GithubState,
  IslandCommand,
  MediaAction,
  MediaControlOutcome,
  MediaState,
  PointerEvent,
  PresenceEvent,
  SettingsNavigatePayload,
  ShapeRect,
  ShelfItem,
  ShortcutAction,
  ShortcutProbeResult,
  ShortcutProblem,
  ShortcutSettings,
  TaskColor,
  TaskItem,
  TtsSpeakOptions,
  TtsSpeakOutcome,
  TtsStatePayload,
} from "./types";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export function isAppError(e: unknown): e is AppErrorPayload {
  return typeof e === "object" && e !== null && "code" in e && "message" in e;
}

export function errorMessage(e: unknown): string {
  if (isAppError(e)) return e.message;
  if (e instanceof Error) return e.message;
  return String(e);
}

export function isSafeHttpUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw.trim());
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

const noopAsync = async (): Promise<void> => {};

export const ipc = {
  openUrl: async (url: string): Promise<void> => {
    const trimmed = url.trim();
    if (!isSafeHttpUrl(trimmed)) return;
    if (isTauri()) {
      await invoke<void>("open_url", { url: trimmed });
    } else if (typeof window !== "undefined") {
      window.open(trimmed, "_blank", "noopener,noreferrer");
    }
  },
  island: {
    setShape: (shape: ShapeRect) => (isTauri() ? invoke<void>("island_set_shape", { shape }) : noopAsync()),
    beginInput: () => (isTauri() ? invoke<void>("island_begin_input") : noopAsync()),
    endInput: (restore: boolean) => (isTauri() ? invoke<void>("island_end_input", { restore }) : noopAsync()),
  },
  settings: {
    open: (target?: SettingsSection | { section?: SettingsSection | string; focus?: string }) => {
      const section = typeof target === "string" ? target : (target?.section ?? null);
      const focus = typeof target === "string" ? null : (target?.focus ?? null);
      return isTauri() ? invoke<void>("settings_open", { section, focus }) : noopAsync();
    },
  },
  shortcuts: {
    problems: () =>
      isTauri() ? invoke<ShortcutProblem[]>("shortcut_problems") : Promise.resolve<ShortcutProblem[]>([]),
    pause: () => (isTauri() ? invoke<void>("shortcut_pause") : noopAsync()),
    resume: () => (isTauri() ? invoke<void>("shortcut_resume") : noopAsync()),
    probe: (action: ShortcutAction, shortcut: string, all: ShortcutSettings) =>
      isTauri()
        ? invoke<ShortcutProbeResult>("shortcut_probe", { action, shortcut, all })
        : Promise.resolve<ShortcutProbeResult>({
            ok: true,
            normalized: shortcut.trim(),
            status: shortcut.trim() ? "ok" : "empty",
            message: null,
          }),
  },
  audio: {
    get: () => invoke<AudioState>("audio_get"),
    setVolume: (percent: number) => invoke<AudioState>("audio_set_volume", { percent: Math.round(percent) }),
    setMute: (muted: boolean) => invoke<AudioState>("audio_set_mute", { muted }),
  },
  brightness: {
    list: () => invoke<DisplayBrightness[]>("brightness_list"),
    set: (percent: number, target?: string) =>
      invoke<DisplayBrightness[]>("brightness_set", { percent: Math.round(percent), target: target ?? null }),
  },
  media: {
    get: () => invoke<MediaState>("media_get"),
    artwork: () => invoke<ArtworkEvent>("media_artwork"),
    /** The playing app's own icon as Windows draws it (PNG data URL). */
    appIcon: (aumid: string) =>
      isTauri() ? invoke<string | null>("media_app_icon", { aumid }) : Promise.resolve<string | null>(null),
    control: (action: MediaAction) => invoke<MediaControlOutcome>("media_control", { action }),
    seek: (positionMs: number) =>
      isTauri() ? invoke<void>("media_seek", { positionMs: Math.max(0, Math.round(positionMs)) }) : noopAsync(),
  },
  tts: {
    speak: (text: string, opts?: TtsSpeakOptions) =>
      invoke<TtsSpeakOutcome>("tts_speak", {
        text,
        voice: opts?.voice ?? null,
        rate: opts?.rate ?? null,
        interrupt: opts?.interrupt ?? true,
      }),
    stop: () => invoke<void>("tts_stop"),
    status: () => invoke<TtsStatePayload>("tts_status"),
  },
  bluetooth: {
    devices: () => (isTauri() ? invoke<BtDevice[]>("bluetooth_devices") : Promise.resolve<BtDevice[]>([])),
    refresh: () => (isTauri() ? invoke<void>("bluetooth_refresh") : noopAsync()),
  },
  weather: {
    get: (place?: string) => invoke<import("../store/weather").Weather>("weather_get", { place: place ?? null }),
  },
  hub: {
    tasksList: () => invoke<TaskItem[]>("hub_tasks_list"),
    taskAdd: (
      title: string,
      opts?: { scheduledDate?: string | null; scheduledTime?: string | null; color?: TaskColor | string | null },
    ) =>
      invoke<TaskItem>("hub_task_add", {
        title,
        scheduledDate: opts?.scheduledDate ?? null,
        scheduledTime: opts?.scheduledTime ?? null,
        color: opts?.color ?? null,
      }),
    taskToggle: (id: string) => invoke<TaskItem>("hub_task_toggle", { id }),
    taskRemove: (id: string) => invoke<void>("hub_task_remove", { id }),

    focusGet: () => invoke<FocusState>("hub_focus_get"),
    focusStart: (title: string, minutes: number, taskId?: string | null) =>
      invoke<FocusState>("hub_focus_start", {
        title,
        minutes: Math.max(1, Math.round(minutes)),
        taskId: taskId ?? null,
      }),
    focusPauseToggle: () => invoke<FocusState>("hub_focus_pause_toggle"),
    focusComplete: () => invoke<FocusState>("hub_focus_complete"),
    focusCancel: () => invoke<FocusState>("hub_focus_cancel"),

    shelfList: () => invoke<ShelfItem[]>("hub_shelf_list"),
    shelfAddFiles: (paths: string[]) => invoke<ShelfItem[]>("hub_shelf_add_files", { paths }),
    shelfAddText: (text: string) => invoke<ShelfItem>("hub_shelf_add_text", { text }),
    shelfPaste: () => invoke<ShelfItem[]>("hub_shelf_paste"),
    shelfRemove: (id: string) => invoke<void>("hub_shelf_remove", { id }),
    shelfClear: () => invoke<void>("hub_shelf_clear"),
    desk: () => invoke<Desk>("hub_desk"),
    shelfThumbnail: (path: string) => invoke<string | null>("hub_shelf_thumbnail", { path }),
    shelfDragOut: (paths: string[]) => invoke<boolean>("hub_shelf_drag_out", { paths }),

    activityGet: () => invoke<ActivityHeatmap>("hub_activity_get"),
    githubGet: (force = false) => invoke<GithubState>("hub_github_get", { force }),
    githubSetLogin: (login: string) => invoke<GithubState>("hub_github_set_login", { login }),
  },
};

type EventMap = {
  "island:pointer": PointerEvent;
  "island:presence": PresenceEvent;
  "island:file-drop": {
    type: "enter" | "over" | "leave" | "drop";
    paths: string[];
    x?: number | null;
    y?: number | null;
  };
  "island:context": { topCovered: boolean };
  "island:blur": null;
  "island:command": IslandCommand;
  "media:changed": MediaState;
  "media:artwork": ArtworkEvent;
  "bluetooth:devices": BtDevice[];
  "update:available": import("../store/updates").UpdateInfo;
  "update:progress": { downloaded: number; total: number | null };
  "bluetooth:low": { name: string; level: number };
  "tts:state": TtsStatePayload;
  "hub:tasks": TaskItem[];
  "hub:focus": FocusState;
  "hub:shelf": ShelfItem[];
  "settings:changed": unknown;
  "settings:navigate": SettingsNavigatePayload;
  "shortcuts:problems": ShortcutProblem[];
};

export function on<K extends keyof EventMap>(event: K, handler: (payload: EventMap[K]) => void): Promise<UnlistenFn> {
  if (!isTauri()) return Promise.resolve(() => {});
  return listen<EventMap[K]>(event, (e) => handler(e.payload));
}
