// What the scroll moves below the film: the line of commands, the island that opens,
// the words that light up with the objects turning between them, and the blue island
// that grows into the download section.
const $ = (id) => document.getElementById(id);
const clamp = (x, a = 0, b = 1) => Math.min(Math.max(x, a), b);
const TURN = 24; // frames in a turning object

/** Frame `n` of a sheet made by art/export.py. */
export function cell(node, n, cols, rows) {
  node.style.backgroundPosition = `${((n % cols) / (cols - 1)) * 100}% ${(Math.floor(n / cols) / (rows - 1)) * 100}%`;
}

/**
 * The graphics card meets every effect of the page once, unseen, while the film is still loading.
 * Without it the first scroll stuttered (frames of 100 to 380 ms on a fresh profile).
 */
export async function warm() {
  const box = document.createElement("div");
  box.className = "warm";
  box.inert = true;
  for (const section of document.querySelectorAll("main > section:not(#top)")) box.append(section.cloneNode(true));
  document.body.append(box);
  for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
  box.remove();
}

/** One island state: the shape follows its picture. Works by click without motion, too. */
export function states() {
  const notch = $("notch");
  const pictures = [...notch.querySelectorAll("img")];
  const items = [...$("states").children];
  let current = 0;
  function show(i) {
    if (i === current) return;
    current = i;
    notch.classList.toggle("is-shut", i < 0);
    if (i >= 0) {
      notch.style.setProperty("--w", pictures[i].dataset.w);
      notch.style.setProperty("--h", pictures[i].dataset.h);
    }
    pictures.forEach((p, n) => p.classList.toggle("on", n === i));
    items.forEach((li, n) => {
      li.classList.toggle("on", n === Math.max(i, 0));
      li.firstElementChild.setAttribute("aria-pressed", n === Math.max(i, 0));
    });
  }
  return { show, items };
}

export function scroll({ show, items }) {
  const belt = $("belt");
  const showcase = $("show");
  const manifest = $("manifest");
  const words = [...manifest.children];
  const spins = [...document.querySelectorAll(".spin")];
  const grow = $("grow");
  const island = $("island");
  let queued = false;
  const SHUT = 0.05; // the share of the pinned way while the island is still closed

  function paint() {
    queued = false;
    const vh = innerHeight;
    const vw = document.documentElement.clientWidth;

    const b = belt.getBoundingClientRect();
    if (b.bottom > 0 && b.top < vh) {
      const k = clamp((vh - b.top) / (vh + b.height));
      belt.style.transform = `translate3d(${vw * 0.35 - k * (belt.scrollWidth - vw * 0.4)}px, 0, 0)`;
    }

    const s = showcase.getBoundingClientRect();
    const k = clamp(-s.top / (s.height - vh));
    const pinned = s.top <= 2 && s.bottom >= vh * 0.55;
    island.classList.toggle("is-away", pinned);
    if (s.top < vh && s.bottom > 0) {
      show(k < SHUT ? -1 : Math.min(items.length - 1, Math.floor(((k - SHUT) / (1 - SHUT)) * items.length)));
    }

    const m = manifest.getBoundingClientRect();
    if (m.top < vh && m.bottom > 0) {
      const lit = ((vh * 0.82 - m.top) / (m.height + vh * 0.22)) * (words.length + 2);
      words.forEach((w, i) => w.style.setProperty("--k", clamp(lit - i).toFixed(3)));
    }
    for (const o of spins) {
      const y = o.getBoundingClientRect().top;
      if (y < -200 || y > vh + 200) continue;
      const d = (y / vh - 0.42) * 2; // faces the reader in the middle, turns away at the edges
      const n = Math.round(d ** 3 * TURN * 0.8 + TURN * 4 + 1) % TURN;
      cell(o, n, 6, 4);
    }

    const g = grow.getBoundingClientRect();
    if (g.top < vh && g.bottom > 0) {
      const open = clamp((vh - g.top) / (vh * 0.85));
      const e = 1 - (1 - open) ** 2.2;
      grow.style.clipPath = open < 1 ? `inset(0 ${(1 - e) * 33}% 0 ${(1 - e) * 33}% round ${(1 - e) * 120 + 40}px ${(1 - e) * 120 + 40}px 0 0)` : "";
    }
  }
  const queue = () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(paint);
  };
  addEventListener("scroll", queue, { passive: true });
  addEventListener("resize", queue);
  document.fonts.ready.then(queue);
  items.forEach((li, i) =>
    li.firstElementChild.addEventListener("click", () => {
      const way = showcase.offsetHeight - innerHeight;
      scrollTo({ top: showcase.offsetTop + way * (SHUT + ((1 - SHUT) * (i + 0.5)) / items.length) });
    }),
  );
  paint();
}
