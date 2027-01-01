// What the built-in widgets show comes from several stores. A window starts
// only the ones its widgets need; the island has all of them running anyway.

import type { WidgetKind } from "./model";

export async function startFeeds(kinds: readonly WidgetKind[]): Promise<void> {
  const has = (...any: WidgetKind[]) => any.some((k) => kinds.includes(k));
  const jobs: Promise<unknown>[] = [import("../store/prefs").then((m) => m.startPrefsFeed())];
  if (has("player")) jobs.push(import("../store/system").then((m) => m.startMediaFeed()));
  if (has("focus", "day"))
    jobs.push(import("../store/hub").then((m) => m.startHubFeed().then(() => m.useHub.getState().refreshAll())));
  if (has("day"))
    jobs.push(
      import("../store/agenda").then((m) => m.startAgendaMirror()),
      import("../store/reminders").then((m) => m.startRemindersFeed()),
    );
  await Promise.allSettled(jobs);
}
