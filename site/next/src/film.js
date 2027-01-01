// The opening film: art/film.py renders it, the scroll plays it.
// A line of glass writes the word by itself, everything after that follows the scroll.
const $ = (id) => document.getElementById(id);
const clamp = (x, a = 0, b = 1) => Math.min(Math.max(x, a), b);
const span = (x, a, b) => clamp((x - a) / (b - a));
const smooth = (x) => x * x * (3 - 2 * x);

const WORD = 29; // the word is written
const LAST = 125; // the cursor has filled the picture with blue
const BLINK = 3;
// Scroll in screens -> frame.
const KEYS = [[0.12, WORD], [1.25, 62], [2.55, 97], [3.75, 122], [4, LAST]];
// Scroll in screens where each line comes and goes.
const LINES = [[0.5, 1.4], [1.55, 2.5], [2.7, 3.5]];
const FPS = 26;

function frameAt(p) {
  let [x0, f0] = [0, WORD];
  for (const [x, f] of KEYS) {
    if (p < x) return f0 + ((f - f0) * (p - x0)) / (x - x0);
    [x0, f0] = [x, f];
  }
  return LAST;
}

class Reel {
  constructor(base, canvas, ready, before) {
    Object.assign(this, { base, canvas, ready, before, ctx: canvas.getContext("2d") });
    this.size();
  }
  size() {
    const { clientWidth: w, clientHeight: h } = this.canvas;
    if (!w || !h) return;
    const k = Math.min(devicePixelRatio, 2, 2048 / w); // the frames are 2048 wide
    this.canvas.width = Math.round(w * k);
    this.canvas.height = Math.round(h * k);
    this.shown = null;
    const set = w / h < 7 / 5 ? "t" : "w";
    if (set !== this.set) {
      this.set = set;
      this.images = {};
      this.load();
    }
  }
  /** The word first, in order; then the rest, coarse to fine, so a fast scroll always has something close. */
  async load() {
    const set = this.set;
    const write = Array.from({ length: WORD + 1 }, (_, i) => i);
    await this.fetch(write, set);
    await this.before();
    if (set !== this.set) return;
    this.written = true;
    this.ready();
    const rest = [];
    for (const step of [8, 4, 2, 1]) {
      for (let i = WORD + 1; i <= LAST; i += step) if (!rest.includes(i)) rest.push(i);
    }
    await this.fetch([...rest, "b0", "b1", "b2"], set);
  }
  async fetch(list, set) {
    const queue = [...list];
    const worker = async () => {
      while (queue.length && set === this.set) {
        const id = queue.shift();
        const img = new Image();
        img.src = `${this.base}/${set}/${String(id).padStart(3, "0")}.webp`;
        try {
          await img.decode();
          if (set === this.set) this.images[id] = img;
          this.shown = null;
          this.ready();
        } catch {
          // A missing frame is covered by its neighbour.
        }
      }
    };
    await Promise.all(Array.from({ length: 6 }, worker));
  }
  draw(want) {
    let img = this.images[want];
    for (let d = 1; !img && d <= LAST; d++) img = this.images[want - d] ?? this.images[want + d];
    if (!img || img === this.shown) return Boolean(img);
    this.shown = img;
    const { width: W, height: H } = this.canvas;
    const k = Math.max(W / img.width, H / img.height);
    const [w, h] = [img.width * k, img.height * k];
    // What matters is in the upper part of the picture: cut from below first.
    this.ctx.drawImage(img, (W - w) / 2, (H - h) * (this.set === "t" ? 0.42 : 0.18), w, h);
    return true;
  }
}

/** `before` is awaited when the word is loaded and not yet being written. */
export function film(base, before) {
  const stage = $("top");
  const hero = $("hero");
  const flood = $("flood");
  const box = $("film");
  const lines = [...$("beats").children];
  const pointer = { x: 0, y: 0, tx: 0, ty: 0 };
  let vh = 1;
  let now = null; // smoothed scroll, in screens
  let started = 0; // when the word began to be written
  let blink = { at: 0, frame: 0 };
  let running = false;
  const reel = new Reel(base, $("reel"), () => wake(), before);
  const born = performance.now();

  function tick(time) {
    running = false;
    const p = (scrollY - stage.offsetTop) / vh;
    now = now === null ? p : now + (p - now) * 0.16;
    if (Math.abs(p - now) < 0.0015) now = p;
    const busy = now !== p;
    let writing = false;

    if (now < 5.2) {
      let frame = Math.round(frameAt(now));
      if (!started && (reel.written || now > 0.1)) started = now > 0.1 ? 1 : time;
      if (frame === WORD) {
        const age = ((time - started) / 1000) * FPS;
        if (!started) frame = time - born > 2500 ? WORD : 0; // a slow network: show the whole word
        else if (age < WORD) {
          frame = Math.floor(age);
          writing = true;
        } else if (time > blink.at) {
          if (blink.at) frame = `b${Math.min(BLINK - 1, Math.floor((time - blink.at) / 55))}`;
          if (!blink.at || time > blink.at + BLINK * 55) blink = { at: time + 2600 + Math.random() * 3800 };
          writing = true;
        }
      }
      if (reel.draw(frame)) box.classList.add("is-live");
      const away = smooth(span(now, 0.05, 0.42));
      hero.style.opacity = 1 - away;
      hero.style.transform = `translateY(${-away * 9}vh)`;
      hero.inert = away > 0.6;
      lines.forEach((li, i) => {
        li.classList.toggle("on", now > LINES[i][0] && now < LINES[i][1]);
        li.classList.toggle("gone", now >= LINES[i][1]);
      });
      flood.style.opacity = span(now, 3.72, 3.95);
      pointer.x += (pointer.tx - pointer.x) * 0.07;
      pointer.y += (pointer.ty - pointer.y) * 0.07;
      box.style.transform = `translate3d(${-pointer.x * 10}px, ${-pointer.y * 6}px, 0) scale(1.02)`;
    }
    const drift = Math.abs(pointer.tx - pointer.x) + Math.abs(pointer.ty - pointer.y) > 0.004;
    if (busy || writing || (drift && now < 4)) wake();
    else if (now < 0.12) setTimeout(wake, 120); // wait for the next blink
  }
  function wake() {
    if (running || document.hidden) return;
    running = true;
    requestAnimationFrame(tick);
  }
  function measure() {
    vh = $("pin").offsetHeight;
    reel.size();
    wake();
  }

  addEventListener("scroll", wake, { passive: true });
  addEventListener("resize", measure);
  document.addEventListener("visibilitychange", wake);
  if (matchMedia("(hover: hover)").matches) {
    $("pin").addEventListener("pointermove", (e) => {
      pointer.tx = (e.clientX / innerWidth) * 2 - 1;
      pointer.ty = (e.clientY / vh) * 2 - 1;
      wake();
    });
  }
  setTimeout(wake, 2600);
  measure();
}
