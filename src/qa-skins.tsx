// Visual QA for the looks of JARVIS's eyes: one big face, the island size and
// every look side by side, with buttons for each mood, expression and tool.
// Served at `/qa/skins.html?skin=silk&mood=idle&emote=heart&activity=search&big=6&grid=0`.

import { useMotionValue } from "motion/react";
import { useEffect, useState } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/onest";
import "./styles/tokens.css";
import "./styles/base.css";
import { LiveAnnouncer } from "./ui/LiveAnnouncer";
import { JarvisFace } from "./island/skins/JarvisFace";
import { type EyeMood, normalizeSkin, SKINS, type SkinId } from "./island/skins/types";
import { ACTIVITIES, type Activity, type Emote } from "./store/emote";

const MOODS: EyeMood[] = ["idle", "attentive", "thinking", "listening", "speaking", "happy", "error", "sleep"];
const EMOTES: Emote[] = [
  "wink",
  "heart",
  "laugh",
  "surprised",
  "shake",
  "boop",
  "star",
  "sad",
  "determined",
  "squint",
  "confused",
  "dizzy",
  "yawn",
  "wake",
];

function App() {
  const q = new URLSearchParams(location.search);
  const [skin, setSkin] = useState<SkinId>(normalizeSkin(q.get("skin") ?? "silk"));
  const [mood, setMood] = useState<EyeMood>((q.get("mood") as EyeMood) || "idle");
  const [emote, setEmote] = useState<Emote | null>((q.get("emote") as Emote) || null);
  const [seq, setSeq] = useState(0);
  const [activity, setActivity] = useState<Activity | null>((q.get("activity") as Activity) || null);
  const [bob, setBob] = useState(false);
  const big = Number(q.get("big") ?? 6);
  const grid = q.get("grid") !== "0";
  const level = useMotionValue(0);
  const lookX = useMotionValue(0);

  useEffect(() => {
    if (mood !== "listening" && mood !== "speaking") {
      level.set(0);
      return;
    }
    let raf = 0;
    const t0 = performance.now();
    const tick = (now: number) => {
      const t = (now - t0) / 1000;
      const v =
        mood === "speaking"
          ? 0.36 + 0.3 * Math.sin(t * 9.5) + 0.16 * Math.sin(t * 4.1)
          : 0.24 + 0.22 * Math.sin(t * 6.2) + 0.12 * Math.cos(t * 3.1);
      level.set(Math.max(0.04, Math.min(0.95, v)));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [mood, level]);

  const fire = (e: Emote) => {
    setEmote(e);
    setSeq((s) => s + 1);
    window.setTimeout(() => setEmote((cur) => (cur === e ? null : cur)), 1800);
  };

  const chip = (on: boolean): React.CSSProperties => ({
    padding: "5px 10px",
    borderRadius: 8,
    border: `1px solid ${on ? "rgba(255,255,255,0.5)" : "rgba(255,255,255,0.12)"}`,
    background: on ? "rgba(255,255,255,0.12)" : "transparent",
    color: "#ddd",
    font: "12px Onest Variable, sans-serif",
    cursor: "pointer",
  });

  const face = { mood, emote, emoteSeq: seq, activity, level, bob, lookX };

  return (
    <div
      style={{
        minHeight: "100vh",
        background: "#000",
        color: "#ccc",
        padding: 20,
        font: "13px Onest Variable, sans-serif",
      }}
    >
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 8 }}>
        {SKINS.map((s) => (
          <button type="button" key={s.id} data-skin={s.id} style={chip(skin === s.id)} onClick={() => setSkin(s.id)}>
            {s.label}
          </button>
        ))}
      </div>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 8 }}>
        {MOODS.map((md) => (
          <button type="button" key={md} data-mood={md} style={chip(mood === md)} onClick={() => setMood(md)}>
            {md}
          </button>
        ))}
        <button type="button" style={chip(bob)} onClick={() => setBob((b) => !b)}>
          music
        </button>
      </div>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 8 }}>
        {EMOTES.map((e) => (
          <button type="button" key={e} data-emote={e} style={chip(emote === e)} onClick={() => fire(e)}>
            {e}
          </button>
        ))}
      </div>
      <div style={{ display: "flex", gap: 6, flexWrap: "wrap", marginBottom: 16 }}>
        <button type="button" style={chip(activity === null)} onClick={() => setActivity(null)}>
          без работы
        </button>
        {ACTIVITIES.map((a) => (
          <button
            type="button"
            key={a.id}
            data-activity={a.id}
            style={chip(activity === a.id)}
            onClick={() => setActivity(a.id)}
          >
            {a.id}
          </button>
        ))}
      </div>

      {/* biome-ignore lint/a11y/noStaticElementInteractions: custom interactive container preserving existing pointer/keyboard behavior */}
      <div
        style={{
          display: "grid",
          placeItems: "center",
          height: 30 * big + 120,
          borderRadius: 20,
          background: "radial-gradient(80% 90% at 50% 40%, #0b0b10, #000)",
        }}
        onMouseMove={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          lookX.set(((e.clientX - r.left) / r.width) * 2 - 1);
        }}
      >
        <JarvisFace skin={skin} scale={big} {...face} />
      </div>

      <div style={{ display: "flex", gap: 24, alignItems: "center", margin: "18px 0" }}>
        <div style={{ background: "#000", border: "1px solid #222", borderRadius: 18, padding: "4px 40px" }}>
          <JarvisFace skin={skin} scale={1} {...face} />
        </div>
        <span>остров, 1×</span>
        <div style={{ background: "#000", border: "1px solid #222", borderRadius: 18, padding: "4px 40px" }}>
          <JarvisFace skin={skin} scale={1.9} {...face} />
        </div>
        <span>настройки, 1.9×</span>
      </div>

      {grid && (
        <div style={{ display: "grid", gridTemplateColumns: "repeat(4, 1fr)", gap: 12 }}>
          {SKINS.map((s) => (
            <div
              key={s.id}
              style={{
                display: "grid",
                placeItems: "center",
                height: 140,
                borderRadius: 14,
                background: "#050507",
                border: "1px solid #1a1a1f",
              }}
            >
              <JarvisFace skin={s.id} scale={2.6} {...face} />
              <span style={{ fontSize: 12 }}>{s.label}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <>
    <LiveAnnouncer />
    <App />
  </>,
);
