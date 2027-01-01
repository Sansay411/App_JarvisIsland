import { film } from "./film.js";
import { fields, historyHtml, notesHtml } from "./release-view.js";
import { cell, scroll, states, warm } from "./scroll.js";

const $ = (id) => document.getElementById(id);
const data = JSON.parse($("data").textContent);
const still = matchMedia("(prefers-reduced-motion: reduce)").matches;

const island = states();
if (still) island.items.forEach((li, i) => li.firstElementChild.addEventListener("click", () => island.show(i)));
else {
  document.documentElement.classList.add("motion");
  film(data.film, warm);
  scroll(island);
}

/* ---- Phrases: the island hears one, then the desktop does it ---- */
const scene = $("scene");
let sceneClock;
let hearing;
function act(id) {
  scene.dataset.phase = "do";
  scene.dataset.scene = id;
  if (id === "numbers") {
    // Where the third button will be once the windows are back in their places (see .win-b).
    const em = scene.clientWidth / 100;
    const [button, page, win] = [".third", ".web", ".win-b"].map((s) => scene.querySelector(s).getBoundingClientRect());
    scene.style.setProperty("--cx", 36 + (button.left - win.left + button.width * 0.62) / em);
    scene.style.setProperty("--cy", 27.4 + (button.top - page.top + button.height * 0.45) / em);
  }
  if (id !== "timer") return;
  let left = 25 * 60;
  const out = $("clock");
  out.textContent = "25:00";
  sceneClock = setInterval(() => {
    left -= 1;
    out.textContent = `${String(Math.floor(left / 60)).padStart(2, "0")}:${String(left % 60).padStart(2, "0")}`;
  }, 1000);
}
function play(button) {
  for (const b of $("say").querySelectorAll("button")) b.setAttribute("aria-pressed", b === button);
  clearInterval(sceneClock);
  clearTimeout(hearing);
  $("heard").textContent = button.textContent;
  scene.dataset.scene = "";
  scene.dataset.phase = "hear";
  hearing = setTimeout(() => act(button.dataset.scene), still ? 0 : 1250);
}
$("say").addEventListener("click", (e) => e.target.dataset.scene && play(e.target));
scene.dataset.scene = "";
new IntersectionObserver(
  ([entry], io) => {
    if (!entry.isIntersecting) return;
    io.disconnect();
    if (!scene.dataset.scene) play($("say").querySelector("[aria-pressed=true]"));
  },
  { threshold: 0.5 },
).observe(scene);

/* ---- Permission card ---- */
const confirmCard = $("confirm");
const question = confirmCard.querySelector(".confirm-q");
const done = confirmCard.querySelector(".confirm-done");
const [deny, allow] = confirmCard.querySelectorAll("button");
confirmCard.addEventListener("click", (e) => {
  const answer = e.target.dataset?.answer;
  if (!answer) return;
  const reset = question.hidden;
  question.hidden = !reset;
  deny.hidden = !reset;
  done.textContent = reset ? "" : data.card[answer === "allow" ? "allowed" : "denied"];
  allow.textContent = reset ? data.card.allow : data.card.again;
  confirmCard.querySelector(".eyes").classList.toggle("happy", !reset);
  if (!reset) allow.focus({ preventScroll: true });
});

/* ---- Memory: any entry can be erased ---- */
$("memory").addEventListener("click", (e) => {
  const button = e.target.closest("button");
  const item = button?.parentElement;
  if (!item || item.classList.contains("is-gone")) return;
  const rest = [...$("memory").children].filter((li) => li !== item && !li.classList.contains("is-gone"));
  item.classList.add("is-gone");
  button.disabled = true;
  if (rest.length) rest[0].querySelector("button").focus({ preventScroll: true });
  else $("empty").textContent = data.empty;
});

/* ---- Esc stops the work, here as in the app ---- */
const key = $("key");
const pill = $("pill");
const TOTAL = 48;
let sorted = 3;
let working = true;
let seen = false;
let down = 0;
let keyClock;
const count = () => ($("pill-count").textContent = working ? `${sorted} ${data.work.of} ${TOTAL}` : "");
/** The cap has seven frames: 0 is up, 6 is down. */
function press(to) {
  clearInterval(keyClock);
  keyClock = setInterval(() => {
    down += Math.sign(to - down);
    cell(key.firstElementChild, down, 4, 2);
    if (down === to) clearInterval(keyClock);
  }, 16);
}
function work(on) {
  if (on === working) return;
  working = on;
  if (on) sorted = 3;
  pill.classList.toggle("is-off", !on);
  pill.querySelector(".eyes").classList.toggle("happy", !on);
  $("pill-text").textContent = on ? data.work.t : data.work.done;
  $("pill-stop").textContent = on ? data.work.stop : data.work.again;
  count();
}
new IntersectionObserver(([entry]) => (seen = entry.isIntersecting), { threshold: 0.3 }).observe(key);
setInterval(() => {
  if (!seen || !working || document.hidden) return;
  sorted = sorted < TOTAL ? sorted + 1 : 3;
  count();
}, 700);
count();
addEventListener("keydown", (e) => {
  if (e.key !== "Escape" || !seen || e.repeat) return;
  press(6);
  work(false);
});
addEventListener("keyup", (e) => e.key === "Escape" && down && press(0));
key.addEventListener("pointerdown", () => press(6));
for (const end of ["pointerup", "pointerleave", "pointercancel"]) key.addEventListener(end, () => down && press(0));
key.addEventListener("click", () => work(false));
$("pill-stop").addEventListener("click", () => work(!working));

/* ---- Eyes: they blink, and follow the pointer ---- */
const face = $("face");
const pairs = [...document.querySelectorAll(".island .eyes, .face .eyes")];
if (!still) {
  const blink = () => {
    for (const p of pairs) p.classList.add("shut");
    setTimeout(() => pairs.forEach((p) => p.classList.remove("shut")), 130);
    setTimeout(blink, 2800 + Math.random() * 4200);
  };
  setTimeout(blink, 2400);
  if (matchMedia("(hover: hover)").matches) {
    addEventListener(
      "pointermove",
      (e) => {
        for (const p of pairs) {
          const box = p.getBoundingClientRect();
          if (box.bottom < 0 || box.top > innerHeight) continue;
          const dx = e.clientX - (box.left + box.width / 2);
          const dy = e.clientY - (box.top + box.height / 2);
          const far = Math.hypot(dx, dy) || 1;
          const k = Math.min(1, far / 320);
          p.style.setProperty("--x", ((dx / far) * k).toFixed(3));
          p.style.setProperty("--y", ((dy / far) * k).toFixed(3));
        }
      },
      { passive: true },
    );
  }
}
for (const a of document.querySelectorAll(".platforms a")) {
  for (const [event, on] of [["pointerenter", true], ["focus", true], ["pointerleave", false], ["blur", false]]) {
    a.addEventListener(event, () => face.querySelector(".eyes").classList.toggle("happy", on));
  }
}

/* ---- Which download is yours ---- */
const cta = $("cta");
const ua = navigator.userAgent;
const phone = /Android|iPhone|iPod/.test(ua) || (/Macintosh|iPad/.test(ua) && navigator.maxTouchPoints > 1);
if (phone) {
  const label = cta.querySelector("span");
  label.textContent = data.hero.ctaPhone;
  cta.href = "#download";
  cta.addEventListener("click", async (e) => {
    e.preventDefault();
    const url = location.origin + location.pathname;
    try {
      if (navigator.share) await navigator.share({ title: document.title, url });
      else {
        await navigator.clipboard.writeText(url);
        label.textContent = data.hero.copied;
      }
    } catch (error) {
      if (error.name !== "AbortError") $("download").scrollIntoView();
    }
  });
} else {
  let platform = "windows";
  if (/Macintosh/.test(ua)) {
    // Safari hides the chip; new Macs are the safer guess, and the Intel build is next to it.
    platform = "mac-arm";
    const high = await navigator.userAgentData?.getHighEntropyValues?.(["architecture"]).catch(() => null);
    if (high?.architecture === "x86") platform = "mac-intel";
    cta.querySelector("span").textContent = data.hero.ctaMac;
    cta.href = high?.architecture ? `/download/${platform}` : "#download";
  }
  document.querySelector(`[data-platform="${platform}"]`)?.classList.add("is-yours");
}

/* ---- Release notes and fresh releases ---- */
const notes = $("notes");
const more = $("more");
function cut() {
  notes.classList.remove("is-cut");
  const long = notes.scrollHeight > 520;
  more.hidden = !long;
  notes.classList.toggle("is-cut", long);
}
more.addEventListener("click", () => {
  notes.classList.remove("is-cut");
  more.setAttribute("aria-expanded", "true");
  more.hidden = true;
});
cut();

let checked = 0;
async function refresh() {
  if (Date.now() - checked < 10 * 60_000) return;
  checked = Date.now();
  try {
    const res = await fetch("/api/releases");
    if (!res.ok) return; // the page already shows the release it was built with
    const list = await res.json();
    if (!list[0]?.version || list[0].version === data.latest) return;
    data.latest = list[0].version;
    for (const [name, value] of Object.entries(fields(list, data.release, data.lang))) {
      for (const node of document.querySelectorAll(`[data-release="${name}"]`)) node.textContent = value;
    }
    notes.innerHTML = notesHtml(list);
    document.querySelector("[data-release-html=history]").innerHTML = historyHtml(list, data.release, data.lang);
    $("fresh").textContent = data.fresh;
    cut();
  } catch {
    // Offline or blocked: same as above.
  }
}
refresh();
document.addEventListener("visibilitychange", () => !document.hidden && refresh());
