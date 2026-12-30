import type { CardSpec } from "./cards/types";

export type OverlayTone = "amber" | "ok" | "warn" | "danger";

export interface OverlayMonitor {
  originX: number;
  originY: number;
  width: number;
  height: number;
  scale: number;
}

export interface ScreenRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface CssRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface Point2D {
  x: number;
  y: number;
}

export interface RawBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface OverlayRingItem {
  kind: "ring";
  id?: string;
  x: number;
  y: number;
  w: number;
  h: number;
  label?: string;
  tone?: OverlayTone;
  seconds?: number;
  persistent?: boolean;
}

export interface OverlayArrowItem {
  kind: "arrow";
  id?: string;
  to: Point2D;
  from?: Point2D;
  targetRect?: RawBox;
  tone?: OverlayTone;
  seconds?: number;
  persistent?: boolean;
}

export interface OverlayCaptionItem {
  kind: "caption";
  id?: string;
  text: string;
  x?: number;
  y?: number;
  step?: number;
  total?: number;
  badge?: string | null;
  hint?: string;
  targetRect?: RawBox;
  tone?: OverlayTone;
  seconds?: number;
  persistent?: boolean;
  closable?: boolean;
}

export interface OverlayCardItem {
  kind: "card";
  id: string;
  anchor?: RawBox;
  spec: CardSpec;
  seconds?: number;
  persistent?: boolean;
}

/** A hand-drawn mark the companion draws around a rect (physical pixels). */
export interface OverlayMarkItem {
  kind: "mark";
  id?: string;
  x: number;
  y: number;
  w: number;
  h: number;
  shape?: "circle" | "underline" | "box" | "arrow";
  label?: string;
  tone?: OverlayTone;
  /** Milliseconds after arrival before the companion starts drawing it. */
  delay?: number;
  seconds?: number;
  persistent?: boolean;
}

/** A numbered badge over a control the user can name by its number. */
export interface OverlayNumberItem {
  kind: "number";
  id?: string;
  x: number;
  y: number;
  w: number;
  h: number;
  n: number;
  seconds?: number;
  persistent?: boolean;
}

/** The user is showing a task: how much is remembered, and how to end it. */
export interface OverlayRecordingItem {
  kind: "recording";
  id?: string;
  steps: number;
  seconds?: number;
  persistent?: boolean;
}

/** What the companion says, in a bubble next to it. */
export interface OverlayBubbleItem {
  kind: "bubble";
  id?: string;
  text: string;
  delay?: number;
  seconds?: number;
  persistent?: boolean;
}

export type OverlayItem =
  | OverlayRingItem
  | OverlayArrowItem
  | OverlayCaptionItem
  | OverlayCardItem
  | OverlayMarkItem
  | OverlayBubbleItem
  | OverlayNumberItem
  | OverlayRecordingItem;

export type OverlayCursorMode = "moving" | "click" | "typing" | "busy";

export interface OverlayCursorState {
  visible: boolean;
  x: number;
  y: number;
  label?: string | null;
  state: OverlayCursorMode;
  clickSeq: number;
  /** How long the flight to this point takes; the click comes right after. */
  travelMs?: number;
}

export interface OverlayCursorPayload {
  cursor: OverlayCursorState | null;
  monitor?: OverlayMonitor;
}

export interface OverlayDrawPayload {
  items: OverlayItem[];
  replace: boolean;
  monitor?: OverlayMonitor;
}

export interface OverlaySnapshot {
  items: OverlayItem[];
  monitor: OverlayMonitor;
  cursor?: OverlayCursorState | null;
}
