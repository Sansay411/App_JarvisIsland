// The small desktop where the phrases are played: an editor, a browser, a taskbar
// and the island. All of it is drawn with text and SVG, so it is sharp at any size.
const eyes = `<span class="eyes" aria-hidden="true"><i></i><i></i></span>`;
const svg = (body, box = 24) => `<svg viewBox="0 0 ${box} ${box}" aria-hidden="true">${body}</svg>`;
const line = (d) => svg(`<path d="${d}" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>`);

const controls = `<span class="ctl">${svg('<path d="M6 12h12M0 0" stroke="currentColor" stroke-width="1.6"/>')}${svg('<rect x="6.5" y="6.5" width="11" height="11" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.6"/>')}${svg('<path d="m7 7 10 10M17 7 7 17" stroke="currentColor" stroke-width="1.6"/>')}</span>`;

// [class, text] pairs: k keyword, s string, c comment, f function, n number.
const code = (note, words) => [
  [["k", "import"], ["", " { say } "], ["k", "from"], ["s", ' "./voice"'], ["", ";"]],
  [],
  [["c", `// ${note}`]],
  [["k", "export function"], ["f", " focus"], ["", "(minutes = "], ["n", "25"], ["", ") {"]],
  [["k", "  const"], ["", " end = Date."], ["f", "now"], ["", "() + minutes * "], ["n", "60_000"], ["", ";"]],
  [],
  [["k", "  const"], ["f", " tick"], ["", " = () => {"]],
  [["k", "    const"], ["", " left = end - Date."], ["f", "now"], ["", "();"]],
  [["k", "    if"], ["", " (left <= "], ["n", "0"], ["", ") "], ["k", "return"], ["f", " say"], ["", "("], ["s", `"${words}"`], ["", ");"]],
  [["f", "    draw"], ["", "(left);"]],
  [["f", "    requestAnimationFrame"], ["", "(tick);"]],
  [["", "  };"]],
  [["f", "  tick"], ["", "();"]],
  [["", "}"]],
  [],
  [["k", "export const"], ["", " pause = () => "], ["f", "say"], ["", "("], ["s", '"ok"'], ["", ");"]],
];

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

function editor(t) {
  const files = ["focus.ts", "voice.ts", "clock.ts", "island.tsx", "theme.css"];
  return `<div class="win win-a">
  <div class="ed-bar"><b>focus.ts</b><span>voice.ts</span>${controls}</div>
  <div class="ed">
    <div class="ed-side"><b>src</b>${files.map((f, i) => `<span${i ? "" : ' class="on"'}>${f}</span>`).join("")}</div>
    <ol class="ed-code">${code(t.note, t.words)
      .map((l) => `<li>${l.map(([c, s]) => (c ? `<i class="${c}">${esc(s)}</i>` : esc(s))).join("")}</li>`)
      .join("")}</ol>
  </div>
  <div class="ed-foot"><span>main</span><span>TypeScript</span><span>UTF-8</span></div>
</div>`;
}

const LINE = [34, 30, 38, 33, 46, 41, 52, 48, 61, 55, 70, 78];
function chart(labels) {
  const at = LINE.map((v, i) => [8 + (i * 284) / (LINE.length - 1), 92 - v]);
  const d = at.map(([x, y], i) => {
    if (!i) return `M${x} ${y}`;
    const [a, b] = at[i - 1];
    const m = (a + x) / 2;
    return `C${m.toFixed(1)} ${b} ${m.toFixed(1)} ${y} ${x.toFixed(1)} ${y}`;
  });
  return `<svg class="chart" viewBox="0 0 300 112" aria-hidden="true">
  <defs><linearGradient id="fill" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#0b57ff" stop-opacity=".28"/><stop offset="1" stop-color="#0b57ff" stop-opacity="0"/></linearGradient></defs>
  ${[20, 44, 68, 92].map((y) => `<path d="M8 ${y}h284" stroke="#dfe7f1" stroke-width=".8"/>`).join("")}
  <path d="${d.join("")}V96H8Z" fill="url(#fill)"/><path d="${d.join("")}" fill="none" stroke="#0b57ff" stroke-width="2.2" stroke-linecap="round"/>
  <circle cx="292" cy="14" r="3.6" fill="#fff" stroke="#0b57ff" stroke-width="2.2"/>
  ${labels.map((l, i) => `<text x="${8 + (i * 284) / (labels.length - 1)}" y="108" text-anchor="${i ? (i === labels.length - 1 ? "end" : "middle") : "start"}">${l}</text>`).join("")}
</svg>`;
}

function browser(t) {
  return `<div class="win win-b">
  <div class="br-tabs"><b>${t.title}</b><span>+</span>${controls}</div>
  <div class="br-bar">${line("M15 5l-7 7 7 7")}${line("M9 5l7 7-7 7")}${line("M19 12a7 7 0 1 1-2-5m2-3v4h-4")}<span>${svg('<path d="M7 11V8a5 5 0 0 1 10 0v3M5.500 11h13v9h-13z" fill="none" stroke="currentColor" stroke-width="2"/>')}reports.local/2026/december</span></div>
  <div class="view"><div class="web">
    <h4>${t.title}</h4><p>${t.sub}</p>
    <div class="btns">${t.buttons.map((b, i) => `<span${i === 2 ? ' class="third"' : ""}>${b}<em>${i + 1}</em></span>`).join("")}</div>
    <div class="stats">${t.stats.map(([n, v, up]) => `<div><span>${n}</span><b>${v}</b><em>${up}</em></div>`).join("")}</div>
    ${chart(t.months)}
    <table>${t.rows.map(([a, b, c]) => `<tr><td>${a}</td><td>${b}</td><td><i style="--v:${c}%"></i></td></tr>`).join("")}</table>
    <h4>${t.next}</h4><p>${t.nextText}</p>
  </div><u class="bar-y"></u></div>
  <div class="toast">${line("M5 13l4 4L19 7")}${t.saved}</div>
</div>`;
}

const APPS = [
  `<rect x="3" y="3" width="8" height="8" rx="1.500" fill="#0b57ff"/><rect x="13" y="3" width="8" height="8" rx="1.500" fill="#3f86ff"/><rect x="3" y="13" width="8" height="8" rx="1.500" fill="#3f86ff"/><rect x="13" y="13" width="8" height="8" rx="1.500" fill="#0b57ff"/>`,
  `<circle cx="10.500" cy="10.500" r="6" fill="none" stroke="#10151d" stroke-width="2.400"/><path d="m15 15 5 5" stroke="#10151d" stroke-width="2.800" stroke-linecap="round"/>`,
  `<path d="M2.500 6a2 2 0 0 1 2-2h5l2 2.500h8a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z" fill="#3f86ff"/><path d="M2.500 10.500h19V18a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z" fill="#9cc3ff"/>`,
  `<circle cx="12" cy="12" r="9.500" fill="#0b57ff"/><path d="M2.500 12h19M12 2.500c5 5.500 5 13.500 0 19M12 2.500c-5 5.500-5 13.500 0 19" fill="none" stroke="#fff" stroke-width="1.500"/>`,
  `<rect x="2.500" y="2.500" width="19" height="19" rx="4.500" fill="#0c1424"/><path d="m9 8-4 4 4 4M15 8l4 4-4 4" fill="none" stroke="#7fb2ff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>`,
  `<rect x="2.500" y="2.500" width="19" height="19" rx="4.500" fill="#e9f1fb"/><path d="M9.500 16.500V7l8-1.500V15" fill="none" stroke="#0b57ff" stroke-width="2"/><circle cx="7.500" cy="16.500" r="2.200" fill="#0b57ff"/><circle cx="15.500" cy="15" r="2.200" fill="#0b57ff"/>`,
  `<rect x="2.500" y="2.500" width="19" height="19" rx="4.500" fill="#fff"/><path d="M6 8h12M6 12h12M6 16h7" stroke="#10151d" stroke-width="2" stroke-linecap="round"/>`,
];

export function desk({ t, name, label, assets }) {
  return `<div class="scene" id="scene" data-scene="tile" role="img" aria-label="${label}" style="background-image:url(${assets.art}/sky.webp)">
  ${editor(t)}
  ${browser(t)}
  <div class="s-island">
    ${eyes}
    <span class="s-say"><i class="wave">${"<u></u>".repeat(9)}</i><b id="heard"></b></span>
    <span class="s-vol">${line("M4 9.500v5h3.500L12 18.500v-13L7.500 9.500zM16 9a4.500 4.500 0 0 1 0 6m2.500-8.500a8 8 0 0 1 0 11")}<i></i><b>30%</b></span>
    <span class="s-time">${svg('<circle cx="12" cy="12" r="9" fill="none" stroke="#39404c" stroke-width="2.800"/><circle class="ring" cx="12" cy="12" r="9" pathLength="100" fill="none" stroke="#fff" stroke-width="2.800" stroke-linecap="round"/>')}<b id="clock">25:00</b></span>
  </div>
  <div class="task">
    <span class="apps">${APPS.map((a, i) => `<i${i === 3 || i === 4 ? ' class="open"' : ""}>${svg(a)}</i>`).join("")}</span>
    <span class="tray">${line("M3 9a14 14 0 0 1 18 0M6 12.500a9 9 0 0 1 12 0M9 16a4.500 4.500 0 0 1 6 0M12 19.500v0")}${line("M4 9.500v5h3.500L12 18.500v-13L7.500 9.500zM16 9a4.500 4.500 0 0 1 0 6")}<span>14:32<br>${t.date}</span></span>
  </div>
  <div class="s-cursor"><img src="${assets.art}/arrow.webp" alt="" width="260" height="270" loading="lazy"><b>${name}</b></div>
</div>`;
}
