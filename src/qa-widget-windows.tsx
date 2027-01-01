import { useState } from "react";
import type { Widget, WidgetColor, WidgetKind, WidgetSize } from "./widgets/model";
import { QA_PAGES } from "./widgets/PageFrame";
import { WidgetShell } from "./widgets/WidgetWindow";

const WINDOW_BOX: Record<WidgetSize, [number, number]> = { s: [170, 170], m: [350, 170], l: [350, 350] };

/** Widgets as windows on a wallpaper: every kind in `&size=s|m|l`, the last
 *  two without a card. */
export function WidgetWindows({ page }: { page: string }) {
  QA_PAGES["html-graphite"] = page;
  const size = (new URLSearchParams(location.search).get("size") ?? "s") as WidgetSize;
  const make = (kind: WidgetKind, color: WidgetColor, config: unknown = null): Widget => ({
    id: `${kind}-${color}`,
    kind,
    title: kind,
    place: "window",
    size,
    shown: true,
    color,
    onTop: false,
    locked: false,
    config,
    hosts: kind === "html" ? ["api.example.com"] : [],
    net: false,
    rev: 0,
    src: "",
  });
  const [list, setList] = useState<Widget[]>([
    make("player", "graphite"),
    make("weather", "graphite"),
    make("clock", "black"),
    make("day", "graphite"),
    make("focus", "mint"),
    make("note", "sun", { text: "Забрать посылку до семи\nПозвонить Олегу" }),
    make("countdown", "coral", { date: `${new Date().getFullYear() + 1}-01-20`, label: "до отпуска" }),
    make("html", "graphite"),
    make("clock", "none"),
    make("weather", "none"),
  ]);
  return (
    <div style={{ display: "flex", flexWrap: "wrap", gap: 18, padding: 24, background: "#55708a", minHeight: "100vh" }}>
      {list.map((w) => (
        <div key={w.id} style={{ width: WINDOW_BOX[w.size][0], height: WINDOW_BOX[w.size][1] }}>
          <WidgetShell
            widget={w}
            onMenu={() => {}}
            change={(p) => setList((all) => all.map((x) => (x.id === w.id ? { ...x, ...p } : x)))}
          />
        </div>
      ))}
    </div>
  );
}
