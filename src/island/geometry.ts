// Island geometry. The island hangs from the top edge of the display like a
// hardware notch: flat top at y = 0, smooth 14px concave shoulders that fuse
// into the bezel, and calm bottom corners whose radius scales with height.

import { CELL_H, GAP, MIN_ROWS } from "../widgets/model";

export const CANVAS_W = 760;
export const CANVAS_H = 640;
/** Radius of the concave shoulders at the top corners. */
export const SHOULDER = 14;
/** Height of the persistent top row (the "brow") that holds the centered eyes. */
export const BROW_H = 36;
/** Height of the resting island over maximised windows. */
export const LIP_H = 10;
/** The chat line under every deck. */
export const ASK_H = 54;
/** The panel under the board while the widgets are arranged. */
export const BOARD_PANEL_H = 142;

/** Shoulders shrink with very short shapes so the lip stays a clean tab. */
export function shoulderFor(h: number): number {
  return Math.min(SHOULDER, Math.max(4, h * 0.55));
}

export type IslandMode =
  | "compact"
  | "peek"
  | "workspace"
  | "voice"
  | "drop"
  | "files"
  | "notice"
  | "clips"
  | "weather"
  | "hello"
  | "event"
  | "secret";
export type PeekDeck = "nook" | "tray" | "sound";

export interface Dims {
  w: number;
  h: number;
}

export function shellReady(w: number, h: number, targetW: number, targetH: number): boolean {
  return Math.abs(w - targetW) <= 12 && Math.abs(h - targetH) <= 8;
}

/** The shell has made enough room for what is inside it. While it grows the
 *  content comes along with it instead of waiting for the end. */
export function roomFor(w: number, h: number, targetW: number, targetH: number): boolean {
  if (shellReady(w, h, targetW, targetH)) return true;
  return h <= targetH && h >= targetH * 0.55 && w >= targetW * 0.86 && w <= targetW + 12;
}

export interface NotchGeometry {
  has_notch: boolean;
  notch_width: number;
  notch_height: number;
  menu_bar_height: number;
}

export const NOTCH_WINGS = 192;

export function notchLayout(geometry?: NotchGeometry | null) {
  const valid =
    geometry &&
    [geometry.notch_width, geometry.notch_height, geometry.menu_bar_height].every((n) => Number.isFinite(n) && n >= 0);
  const hasNotch = Boolean(valid && geometry.has_notch && geometry.notch_width > 0 && geometry.notch_height > 0);
  return {
    hasNotch,
    exclusion: hasNotch ? geometry!.notch_width : 0,
    top: hasNotch ? geometry!.notch_height : 0,
    compactHeight: hasNotch
      ? geometry!.notch_height
      : valid && geometry.menu_bar_height > 0
        ? geometry.menu_bar_height
        : null,
  };
}

export interface DimsContext {
  notch?: NotchGeometry | null;
  hasMedia: boolean;
  hasActivity: boolean;
  hasFocus?: boolean;
  /** JARVIS works on a request: the compact island says what it is doing. */
  thinking?: boolean;
  ttsSpeaking?: boolean;
  missionActive?: boolean;
  peekDeck?: PeekDeck;
  /** Rows of widgets on «Обзор»; 0 when the widgets are hidden. */
  boardRows?: number;
  /** The board is being arranged: its panel stands below. */
  boardEditing?: boolean;
  /** Running background jobs shown as rows in the peek view (max 2). */
  jobRows: number;
  /** Focus, timer and stopwatch rows in the peek view (max 4). */
  clockRows?: number;
  /** A maximised window's title bar is under the island: rest as a thin lip. */
  lip: boolean;
  /** A confirmation is waiting (shown inline in the voice view). */
  confirm: boolean;
  /** A timer or stopwatch pill in the voice view. */
  voiceClock?: boolean;
  /** A circled/picked screen area chip in the voice view. */
  voiceArea?: boolean;
  /** Measured height of the chat over its line; without it a deck is shown. */
  askH?: number;
  /** Measured height of the file card. */
  filesH?: number;
  /** Measured height of the clipboard panel. */
  clipsH?: number;
  /** Measured height of the secure key prompt. */
  secretH?: number;
}

export function dimsFor(mode: IslandMode, ctx: DimsContext): Dims {
  const dims = baseDimsFor(mode, ctx);
  const notch = notchLayout(ctx.notch);
  if (mode === "compact") {
    return {
      w: notch.hasNotch ? Math.max(dims.w, notch.exclusion + NOTCH_WINGS) : dims.w,
      h: notch.compactHeight ?? dims.h,
    };
  }
  return { w: notch.hasNotch ? Math.max(dims.w, notch.exclusion + NOTCH_WINGS) : dims.w, h: dims.h + notch.top };
}

function baseDimsFor(mode: IslandMode, ctx: DimsContext): Dims {
  switch (mode) {
    case "compact": {
      if (ctx.lip) return { w: 132, h: LIP_H };
      if (ctx.thinking) return { w: 332, h: BROW_H };
      const dual = ctx.hasMedia && Boolean(ctx.hasFocus || ctx.hasActivity || ctx.ttsSpeaking);
      if (dual) return { w: 262, h: BROW_H };
      if (ctx.hasMedia || ctx.hasFocus || ctx.hasActivity || ctx.ttsSpeaking) return { w: 228, h: BROW_H };
      return { w: 174, h: BROW_H };
    }
    case "peek": {
      // Every opened deck has one width, so switching tabs only changes height.
      const W = 640;
      const stripRows = ctx.jobRows + (ctx.clockRows ?? 0) + (ctx.missionActive ? 1 : 0);
      const extraH = stripRows * 28;
      if (ctx.askH !== undefined) {
        const talk = Math.min(400, Math.max(64, Math.round(ctx.askH)));
        return { w: W, h: BROW_H + talk + ASK_H + extraH };
      }
      // Two rows of widgets are as tall as «Полка»: switching tabs moves nothing.
      const nook = ctx.peekDeck === undefined || ctx.peekDeck === "nook";
      const rows = nook ? (ctx.boardRows ?? MIN_ROWS) : MIN_ROWS;
      const board = rows === 0 ? BROW_H + 8 : BROW_H + 16 + rows * CELL_H + (rows - 1) * GAP;
      const panel = nook && ctx.boardEditing ? BOARD_PANEL_H : 0;
      const h = (ctx.peekDeck === "sound" ? 262 : board + panel) + ASK_H + extraH;
      // A tall board scrolls: the window of the island ends below it.
      return { w: W, h: panel ? Math.min(h, 612) : h };
    }
    case "voice":
      return { w: 420, h: 112 + (ctx.voiceClock ? 34 : 0) + (ctx.voiceArea ? 34 : 0) + (ctx.confirm ? 48 : 0) };
    case "drop":
      return { w: 468, h: 144 };
    case "notice":
      return { w: 428, h: 128 };
    case "hello":
      return { w: 456, h: 104 };
    case "event":
      return { w: 548, h: 108 };
    case "weather":
      return { w: 580, h: 196 };
    case "files":
      return { w: 492, h: Math.min(450, Math.max(156, Math.round(ctx.filesH ?? 0))) };
    case "clips":
      return { w: 472, h: Math.min(440, Math.max(174, Math.round(ctx.clipsH ?? 0))) };
    case "secret":
      return { w: 468, h: Math.min(420, Math.max(210, Math.round(ctx.secretH ?? 248))) };
    case "workspace":
      return { w: 640, h: 600 };
  }
}

export function bottomRadius(h: number): number {
  // Compact is a crisp hardware capsule; taller decks settle on a calm 30px squircle.
  if (h <= BROW_H + 2) return Math.min(h / 2, 16);
  return Math.min(30, 16 + (h - BROW_H) * 0.1);
}

/**
 * SVG path of the notch, drawn in a box of (w + 2s) × h where `s` is the
 * concave shoulder radius. The body spans x ∈ [s, s + w], flush at y = 0.
 */
export function notchPath(w: number, h: number, r: number, s: number = SHOULDER): string {
  const L = s;
  const R = s + w;
  const rr = Math.max(0, Math.min(r, w / 2, h - s));
  return [
    `M0,0`,
    // left shoulder: concave quarter circle centred at (0, s)
    `A${s},${s} 0 0 1 ${L},${s}`,
    `L${L},${h - rr}`,
    `A${rr},${rr} 0 0 0 ${L + rr},${h}`,
    `L${R - rr},${h}`,
    `A${rr},${rr} 0 0 0 ${R},${h - rr}`,
    `L${R},${s}`,
    // right shoulder, mirrored
    `A${s},${s} 0 0 1 ${R + s},0`,
    `Z`,
  ].join(" ");
}

/** Interactive rect sent to the native hit-tester (`spanW` widens hit-testing when bezel satellites are shown). */
export function shapeRect(d: Dims, spanW?: number) {
  const w = Math.min(CANVAS_W, Math.max(d.w, spanW ?? d.w));
  return { x: (CANVAS_W - w) / 2, y: 0, width: w, height: d.h };
}
