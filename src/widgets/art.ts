// The picture of every kind of widget (256 px, same clay style as the rest).

import focus from "../settings/art/focus.webp";
import calendar from "./art/calendar.webp";
import clock from "./art/clock.webp";
import countdown from "./art/countdown.webp";
import note from "./art/note.webp";
import own from "./art/own.webp";
import weather from "./art/partly_day.webp";
import player from "./art/player.webp";
import type { WidgetKind } from "./model";

const ART: Record<WidgetKind, string> = { player, weather, clock, day: calendar, focus, note, countdown, html: own };
export const widgetArt = (kind: WidgetKind) => ART[kind];
