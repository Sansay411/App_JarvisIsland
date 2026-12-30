// Everything that moves with the scroll: the bee, the dive into its visor,
// the "where is the button" story and the bee coming apart.
// Frames are rendered by art/bee.py; here they are only picked and drawn.
const $ = (id) => document.getElementById(id);
const clamp = (x) => Math.min(Math.max(x, 0), 1);
const span = (x, a, b) => clamp((x - a) / (b - a));
const smooth = (x) => x * x * (3 - 2 * x);
const mix = (a, b, k) => a + (b - a) * k;

// Where the eyes are in the last frame of the dive, as shares of the frame.
const EYES = { x: [0.1694, 0.8299], y: 0.4994, w: 0.3216, h: 0.692 };
const DIVE = 2; // screens of scroll until the visor fills the view
const SHRINK = 2.75; // the visor has become the island
const PARTS = [0.33, 0.405, 0.53, 0.635, 0.82]; // x of each named part in the last frame

class Frames {
  constructor(base, canvas, sets) {
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.base = base;
    this.images = Object.fromEntries(Object.entries(sets).map(([name, count]) => [name, new Array(count)]));
    this.size();
  }
  size() {
    const width = Math.round(this.canvas.offsetWidth * Math.min(devicePixelRatio, 2));
    const ratio = this.canvas.offsetHeight / this.canvas.offsetWidth || 1;
    if (!width) return;
    this.canvas.width = Math.min(width, 1700);
    this.canvas.height = Math.round(this.canvas.width * ratio);
    this.dir ??= width > 900 ? "l" : "s";
    this.last = null;
  }
  /** Coarse frames first, so that a fast scroll always has something close to show. */
  async load(name) {
    const list = this.images[name];
    const order = [];
    for (const step of [8, 4, 2, 1]) {
      for (let i = 0; i < list.length; i += step) if (!order.includes(i)) order.push(i);
    }
    const worker = async () => {
      while (order.length) {
        const i = order.shift();
        const img = new Image();
        img.src = `${this.base}/${this.dir}/${name}-${String(i).padStart(3, "0")}.webp`;
        await img.decode().then(
          () => {
            list[i] = img;
            this.last = null;
            wake();
          },
          () => {}, // a missing frame is covered by its neighbour
        );
      }
    };
    await Promise.all([worker(), worker(), worker(), worker()]);
  }
  draw(name, at) {
    const list = this.images[name];
    const want = Math.round(clamp(at) * (list.length - 1));
    let found = -1;
    for (let d = 0; d < list.length && found < 0; d++) {
      if (list[want - d]) found = want - d;
      else if (list[want + d]) found = want + d;
    }
    if (found < 0) return false;
    if (this.last === list[found]) return true;
    this.last = list[found];
    this.ctx.clearRect(0, 0, this.canvas.width, this.canvas.height);
    this.ctx.drawImage(this.last, 0, 0, this.canvas.width, this.canvas.height);
    return true;
  }
}

let wake = () => {};

export function mount(base, still) {
  if (still) return;
  document.documentElement.classList.add("motion");

  const stage = $("top");
  const parts = $("parts");
  const island = $("island");
  const hero = $("hero");
  const bee = $("bee");
  const word = $("word");
  const foot = $("hero-foot");
  const visor = $("visor");
  const eyes = [...visor.children];
  const story = $("story");
  const lines = [...story.querySelectorAll(".line")];
  const app = $("app");
  const target = $("target");
  const flyer = $("flyer");
  const [dots, ring] = $("trail").children;
  const leads = [...$("leads").children];
  const labels = [...$("labels").children];

  const dive = new Frames(base, $("dive"), { dive: 48, hero: 12 });
  const apart = new Frames(base, $("apart"), { parts: 48 });
  const sprite = new Frames(base, flyer, { fly: 8 });
  sprite.dir = "s";
  dive.load("hero").then(() => dive.load("dive"));
  // The rest is far down the page: wait until the visitor heads there.
  addEventListener(
    "scroll",
    () => {
      sprite.load("fly");
      apart.load("parts");
    },
    { once: true, passive: true },
  );

  let vh = 1;
  let vw = 1;
  let now = null; // smoothed scroll, in screens
  let nowParts = 0;
  let path = null;
  const pointer = { x: 0, y: 0, tx: 0, ty: 0 };

  function measure() {
    vh = $("top").firstElementChild.offsetHeight;
    vw = document.documentElement.clientWidth;
    for (const f of [dive, apart, sprite]) f.size();
    path = null;
    wake();
  }

  /** From the island, one loop on the way, to the corner of the button. */
  function flight() {
    const from = island.getBoundingClientRect();
    const to = target.getBoundingClientRect();
    const pin = story.getBoundingClientRect();
    const a = { x: from.left + from.width / 2 - pin.left, y: from.bottom - pin.top + 6 };
    const b = { x: to.left + to.width / 2 - pin.left, y: to.bottom - pin.top + flyer.offsetHeight * 0.42 };
    const side = Math.min(vw * 0.24, 320);
    const low = Math.min(b.y + vh * 0.26, vh - flyer.offsetHeight * 0.6);
    const r = Math.min(vw * 0.1, 90);
    const m = { x: a.x - side * 0.55, y: low };
    dots.setAttribute(
      "d",
      `M${a.x} ${a.y} C${a.x - side * 1.3} ${a.y + 60} ${m.x - side} ${low} ${m.x} ${low} C${m.x + r * 1.9} ${low} ${m.x + r * 1.7} ${low - r * 2} ${m.x + r * 0.4} ${low - r * 1.9} C${m.x - r} ${low - r * 1.7} ${m.x - r * 0.6} ${low} ${m.x + r} ${low} C${b.x - 40} ${low} ${b.x} ${b.y + 90} ${b.x} ${b.y}`,
    );
    const w = to.width / 2 + 16;
    const h = to.height / 2 + 13;
    const c = { x: b.x, y: to.top + to.height / 2 - pin.top };
    // Drawn by hand: it starts high, goes round and overshoots its own beginning.
    ring.setAttribute(
      "d",
      `M${c.x - w * 0.55} ${c.y - h * 0.98} C${c.x + w * 0.7} ${c.y - h * 1.35} ${c.x + w * 1.12} ${c.y - h * 0.5} ${c.x + w} ${c.y + h * 0.1} C${c.x + w * 0.85} ${c.y + h * 1.1} ${c.x - w * 0.7} ${c.y + h * 1.25} ${c.x - w} ${c.y + h * 0.25} C${c.x - w * 1.15} ${c.y - h * 0.65} ${c.x - w * 0.35} ${c.y - h * 1.2} ${c.x + w * 0.3} ${c.y - h * 1.02}`,
    );
    const points = Array.from({ length: 121 }, (_, i) => dots.getPointAtLength((dots.getTotalLength() * i) / 120));
    path = { points, ring: ring.getTotalLength() };
  }

  function drawHero(t, time) {
    const on = t < DIVE;
    hero.style.visibility = on ? "" : "hidden";
    island.classList.toggle("is-diving", t < SHRINK);
    if (!on) return;
    const p = t / DIVE;
    const calm = 1 - span(p, 0, 0.5);
    const drawn = p < 0.012 ? dive.draw("hero", (Math.floor(time / 42) % 12) / 11) : dive.draw("dive", p);
    if (drawn) $("poster").classList.add("is-done");
    // On a phone the bee is wider than the screen; the visor has to fit again.
    const fit = mix(1, Math.min((vw * 1.12) / bee.offsetWidth, 1), smooth(span(p, 0.35, 0.95)));
    const home = smooth(span(p, 0.1, 0.8));
    const css = getComputedStyle(bee).translate.split(" ");
    const dx = -(50 + Number.parseFloat(css[0] || -50)) * home;
    const dy = -(50 + Number.parseFloat(css[1] || -50)) * home;
    bee.style.transform = `translate(${dx}%, ${dy}%) translate(${pointer.x * 16 * calm}px, ${(Math.sin(time / 900) * 9 + pointer.y * 10) * calm}px) scale(${fit})`;
    word.style.transform = `translate(${-pointer.x * 8 * calm}px, ${-smooth(span(p, 0.05, 0.6)) * vh * 0.75}px)`;
    foot.style.opacity = 1 - span(p, 0.03, 0.16);
    foot.style.visibility = p > 0.16 ? "hidden" : "";
  }

  function drawVisor(t) {
    const on = t >= DIVE && t < SHRINK;
    visor.style.visibility = on ? "visible" : "hidden";
    if (!on) return;
    const k = smooth(span(t, DIVE + 0.05, SHRINK));
    const to = island.getBoundingClientRect();
    const top = mix(0, to.top, k);
    const side = mix(0, (vw - to.width) / 2, k);
    visor.style.clipPath = `inset(${top}px ${side}px ${mix(0, vh - to.bottom, k)}px round ${24 * k + 90 * Math.sin(Math.PI * k)}px)`;
    const width = Math.min(bee.offsetWidth, vw * 1.12);
    const height = (width * 880) / 1408;
    eyes.forEach((eye, i) => {
      const w = mix(EYES.w * height, 8, k);
      const h = mix(EYES.h * height, 18, k);
      const x = mix(vw / 2 + (EYES.x[i] - 0.5) * width, vw / 2 + (i ? 8.5 : -8.5), k);
      const y = mix(vh / 2 + (EYES.y - 0.5) * height, to.top + to.height / 2, k);
      eye.style.cssText = `width:${w}px;height:${h}px;transform:translate(${x - w / 2}px,${y - h / 2}px)`;
    });
  }

  function drawStory(t, time) {
    const on = t > DIVE && t < 6;
    story.style.visibility = on ? "" : "hidden";
    if (!on) return;
    const rise = 1 - smooth(span(t, DIVE + 0.1, SHRINK + 0.1));
    app.style.transform = rise ? `translateY(${rise * 34}vh) rotateX(${rise * 38}deg)` : "";
    const cuts = [-1, 3.95, 4.5, 9];
    lines.forEach((line, i) => {
      const k = Math.min(i ? span(t, cuts[i], cuts[i] + 0.14) : 1, 1 - span(t, cuts[i + 1] - 0.14, cuts[i + 1]));
      line.style.opacity = k;
      line.style.transform = `translateY(${(t > cuts[i + 1] - 0.14 ? -1 : 1) * (1 - k) * 26}px)`;
    });
    const go = smooth(span(t, 2.95, 3.95));
    const draw = smooth(span(t, 3.9, 4.35));
    target.classList.toggle("is-pressed", t > 4.62);
    flyer.style.visibility = go > 0 ? "visible" : "hidden";
    if (rise) {
      path = null;
      dots.setAttribute("d", "");
      ring.setAttribute("d", "");
      return;
    }
    if (!path) flight();
    const at = Math.min(Math.floor(go * 120), 119);
    const a = path.points[at];
    const b = path.points[at + 1];
    const k = go * 120 - at;
    const size = flyer.offsetWidth;
    const angle = go >= 1 ? 0 : (Math.atan2(b.y - a.y, b.x - a.x) * 180) / Math.PI + 90;
    const bob = go >= 1 ? Math.sin(time / 500) * 4 : 0;
    flyer.style.transform = `translate(${mix(a.x, b.x, k) - size / 2}px, ${mix(a.y, b.y, k) - size / 2 + bob}px) rotate(${angle}deg) scale(${mix(0.25, 1, span(go, 0, 0.18))})`;
    sprite.draw("fly", (Math.floor(time / 32) % 8) / 7);
    // A short tail follows the bee and catches up with it at the button.
    const flown = path.points.slice(Math.max(0, at - 42, Math.round(120 * span(t, 3.4, 4.3))), at + 1);
    dots.setAttribute("d", go > 0 && flown.length > 1 ? `M${flown.map((q) => `${q.x} ${q.y}`).join("L")}` : "");
    ring.style.strokeDasharray = path.ring;
    ring.style.strokeDashoffset = path.ring * (1 - draw);
    ring.style.visibility = draw > 0 ? "" : "hidden";
  }

  function drawParts(t) {
    const open = span(t, -0.35, 1.25);
    apart.draw("parts", open);
    const pin = parts.firstElementChild.getBoundingClientRect();
    const view = apart.canvas.getBoundingClientRect();
    const wide = view.width > view.height;
    labels.forEach((label, i) => {
      const k = smooth(span(t, 0.75 + i * 0.13, 1.15 + i * 0.13));
      label.style.opacity = k;
      label.style.transform = `translateY(${(1 - k) * 18}px)`;
      if (!wide) return;
      const box = label.getBoundingClientRect();
      const x = view.left - pin.left + view.width * PARTS[i];
      const y = view.top - pin.top + view.height * (i === 3 ? 0.86 : 0.74);
      const end = { x: box.left - pin.left + 0.5, y: label.offsetTop - 14 };
      const turn = end.y - 26;
      leads[i].setAttribute("d", `M${x} ${Math.min(y, turn - 12)}V${turn}L${end.x} ${end.y}`);
      leads[i].style.opacity = k;
    });
  }

  let running = false;
  function tick(time) {
    const target = clamp(scrollY / (stage.offsetHeight || 1)) * (stage.offsetHeight / vh);
    const targetParts = (scrollY - parts.offsetTop) / vh;
    now = now === null || Math.abs(target - now) > 3 ? target : mix(now, target, 0.16);
    nowParts = Math.abs(targetParts - nowParts) > 3 ? targetParts : mix(nowParts, targetParts, 0.16);
    pointer.x = mix(pointer.x, pointer.tx, 0.06);
    pointer.y = mix(pointer.y, pointer.ty, 0.06);
    drawHero(now, time);
    drawVisor(now);
    drawStory(now, time);
    if (nowParts > -1.2 && nowParts < 3.6) drawParts(nowParts);
    const settled = Math.abs(target - now) < 0.0005 && Math.abs(targetParts - nowParts) < 0.0005;
    const alive = now < 0.6 || (now > 2.9 && now < 6);
    running = !document.hidden && (!settled || alive);
    if (running) requestAnimationFrame(tick);
  }
  wake = () => {
    if (running) return;
    running = true;
    requestAnimationFrame(tick);
  };

  addEventListener("scroll", wake, { passive: true });
  addEventListener("resize", measure);
  document.addEventListener("visibilitychange", wake);
  document.fonts.ready.then(measure);
  if (matchMedia("(hover: hover)").matches) {
    hero.addEventListener("pointermove", (e) => {
      pointer.tx = (e.clientX / vw) * 2 - 1;
      pointer.ty = (e.clientY / vh) * 2 - 1;
    });
  }
  measure();
}
