import { fields, historyHtml, notesHtml } from "./release-view.js";
import { mount } from "./stage.js";

const $ = (id) => document.getElementById(id);
const data = JSON.parse($("data").textContent);
const still = matchMedia("(prefers-reduced-motion: reduce)");

mount(data.frames, still.matches);

/* ---- Phrases ---- */
const scene = $("scene");
let sceneClock;
function play(button) {
  for (const b of $("say").querySelectorAll("button")) b.setAttribute("aria-pressed", b === button);
  const id = button.dataset.scene;
  // Leave the state for a frame so that pressing the same phrase plays it again.
  scene.dataset.scene = "";
  requestAnimationFrame(() => requestAnimationFrame(() => (scene.dataset.scene = id)));
  clearInterval(sceneClock);
  if (id === "timer") {
    let left = 25 * 60;
    const out = scene.querySelector(".s-time");
    out.textContent = "25:00";
    sceneClock = setInterval(() => {
      left -= 1;
      out.textContent = `${String(Math.floor(left / 60)).padStart(2, "0")}:${String(left % 60).padStart(2, "0")}`;
    }, 1000);
  }
}
$("say").addEventListener("click", (e) => e.target.dataset.scene && play(e.target));
scene.dataset.scene = "";
new IntersectionObserver(
  ([entry], io) => {
    if (!entry.isIntersecting) return;
    io.disconnect();
    if (!scene.dataset.scene) play($("say").querySelector("[aria-pressed=true]"));
  },
  { threshold: 0.6 },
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
    for (const [key, value] of Object.entries(fields(list, data.release, data.lang))) {
      for (const node of document.querySelectorAll(`[data-release="${key}"]`)) node.textContent = value;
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

/* The island over black sections: a lighter body and a clear edge. */
const island = $("island");
const blacks = [$("hero"), ...document.querySelectorAll(".on-black")];
function lift() {
  const y = island.offsetTop + island.offsetHeight / 2;
  const over = blacks.some((el) => {
    const box = el.getBoundingClientRect();
    return el.style.visibility !== "hidden" && box.top <= y && box.bottom > y;
  });
  island.classList.toggle("is-lifted", over);
}
addEventListener("scroll", () => requestAnimationFrame(lift), { passive: true });
addEventListener("resize", lift);
// The stage hides the hero a few frames after the scroll has stopped.
new MutationObserver(lift).observe($("hero"), { attributes: true, attributeFilter: ["style"] });
lift();
