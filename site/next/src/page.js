import { desk } from "./desk.js";
import { marks } from "./marks.js";
import { fields, historyHtml, notesHtml } from "./release-view.js";

const SITE = "https://jarvis-island-next.vercel.app";
const REPO = "https://github.com/Sansay411/App_JarvisIsland";
const SUBSCRIBE = "https://t.me/desk_voice_bot?start=pro";
const down = `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v11m0 0 5-5m-5 5-5-5M5 20h14"/></svg>`;
const eyes = `<span class="eyes" aria-hidden="true"><i></i><i></i></span>`;

/** Words that come up one after another, kept whole for screen readers. */
const words = (text, from = 0) =>
  text
    .split(" ")
    .map((w, i) => `<span class="w"><span style="--i:${from + i}">${w}</span></span>`)
    .join(" ");

/** Real size of each island state in the app, in its own pixels. */
export const STATES = { nook: [640, 280], tray: [640, 280], work: [640, 449], event: [548, 108] };

export function page({ t, lang, releases, assets }) {
  const f = fields(releases, t.release, lang);
  const r = (key, tag = "span", cls = "") => `<${tag}${cls ? ` class="${cls}"` : ""} data-release="${key}">${f[key] ?? ""}</${tag}>`;
  const url = `${SITE}${lang === "ru" ? "/" : "/en/"}`;
  const { beats, phrases, show, does, plans, safe, download } = t;
  const client = { lang, film: assets.film, release: t.release, hero: t.hero, fresh: download.fresh, card: safe.card, work: safe.work, empty: does.empty };
  const frame = (n, lazy, alt = "") =>
    `<picture><source media="(max-aspect-ratio: 7/5)" srcset="${assets.film}/t/${n}.webp"><img src="${assets.film}/w/${n}.webp" alt="${alt}" width="2048" height="1152"${lazy ? ' loading="lazy"' : ' fetchpriority="high"'}></picture>`;
  const spin = (id) => `<i class="spin" style="background-image:url(${assets.art}/${id}.webp)" aria-hidden="true"></i>`;
  const cross = `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><path d="m7 7 10 10M17 7 7 17"/></svg>`;
  const proof = [
    `<div class="marks">${marks.openai}${marks.gemini}${marks.claude}${marks.ollama}</div>`,
    `<ul class="memory" id="memory">${does.memory.map((m) => `<li><span>${m}</span><button type="button" aria-label="${does.erase}: ${m}">${cross}</button></li>`).join("")}</ul><p class="empty" id="empty" role="status"></p>`,
    `<a class="code" href="${REPO}">${marks.github}<span>${does.code}</span></a>`,
  ];

  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>${t.title}</title>
<meta name="description" content="${t.description}">
<meta name="theme-color" content="#c4dff7">
<link rel="canonical" href="${url}">
<link rel="alternate" hreflang="ru" href="${SITE}/">
<link rel="alternate" hreflang="en" href="${SITE}/en/">
<link rel="alternate" hreflang="x-default" href="${SITE}/">
<meta property="og:type" content="website">
<meta property="og:url" content="${url}">
<meta property="og:locale" content="${lang === "ru" ? "ru_RU" : "en_US"}">
<meta property="og:title" content="${t.title}">
<meta property="og:description" content="${t.description}">
<meta property="og:image" content="${SITE}${assets[`share-${lang}.jpg`]}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" type="image/svg+xml" href="${assets["icon.svg"]}">
<link rel="preload" href="${assets["display.woff2"]}" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="${assets[lang === "ru" ? "onest-cyrillic.woff2" : "onest-latin.woff2"]}" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${assets["styles.css"]}">
<script type="module" src="${assets["app.js"]}"></script>
</head>
<body>
<a class="skip" href="#phrases">${t.skip}</a>

<header class="island" id="island" aria-label="${t.nav.label}">
  <a class="brand" href="#top" aria-label="${t.nav.home}">Jarvis</a>
  ${eyes}
  <span class="island-r"><a href="${t.other.href}" hreflang="${t.other.lang}" lang="${t.other.lang}" aria-label="${t.other.name}">${t.other.label}</a><a class="go" href="#download">${t.nav.download}</a></span>
</header>

<main id="main">
<div class="stage" id="top">
  <div class="stage-pin" id="pin">
    <div class="film" id="film">${frame("029", false, t.hero.picture)}<canvas id="reel" aria-hidden="true"></canvas></div>
    <section class="hero" id="hero">
      <h1>${t.hero.h1.map((x, i) => `<span class="row">${words(x, i * 2)}</span>`).join(" ")}</h1>
      <div class="hero-side">
        <p class="lead">${t.hero.lead}</p>
        <a class="btn" id="cta" href="/download/windows">${down}<span>${t.hero.cta}</span></a>
        <p class="meta">${r("meta")}<a href="#download">${t.hero.others}</a></p>
      </div>
    </section>
    <ol class="beats" id="beats">${beats
      .map((b, i) => `<li>${frame(["052", "080", "106"][i], true)}<h2>${words(b.t)}</h2><p class="lead">${b.p}</p></li>`)
      .join("")}</ol>
    <div class="flood" id="flood" aria-hidden="true"></div>
  </div>
</div>

<section class="phrases" id="phrases">
  <p class="belt" id="belt" aria-hidden="true">${phrases.belt.map((x) => `<span>${x}</span>`).join("")}</p>
  <div class="phrases-text">
    <h2>${phrases.h2}</h2>
    <p class="lead">${phrases.lead}</p>
    <ul class="say" id="say">${phrases.list
      .map(
        (p, i) =>
          `<li><button type="button" data-scene="${p.id}" aria-pressed="${i === 0}">${p.say}</button><p><span>${p.does}</span></p></li>`,
      )
      .join("")}</ul>
    <p class="note">${phrases.note}</p>
  </div>
  <div class="scene-wrap">
    ${desk({ t: phrases.scene, name: phrases.cursor, label: phrases.label, assets })}
  </div>
</section>

<section class="show" id="show">
  <div class="show-pin" style="background-image:url(${assets.art}/sky.webp)">
    <div class="notch" id="notch" style="--w:${STATES.nook[0]};--h:${STATES.nook[1]}">
      ${eyes}
      <div class="notch-in">${show.list
        .map(
          (s, i) =>
            `<img src="${assets.art}/ui-${s.id}.webp" data-w="${STATES[s.id][0]}" data-h="${STATES[s.id][1]}" width="${STATES[s.id][0]}" height="${STATES[s.id][1]}" alt="${show.picture}: ${s.t}" loading="lazy"${i ? "" : ' class="on"'}>`,
        )
        .join("")}</div>
    </div>
    <div class="show-text">
      <h2>${show.h2}</h2>
      <ul id="states">${show.list
        .map((s, i) => `<li${i ? "" : ' class="on"'}><button type="button" aria-pressed="${!i}">${s.t}</button><p>${s.p}</p></li>`)
        .join("")}</ul>
      <p class="note">${show.note}</p>
    </div>
  </div>
</section>

<section class="does" id="does">
  <h2 class="sr">${does.h2}</h2>
  <p class="manifest" id="manifest">${does.text
    .split(" ")
    .map((w) => (/^\{/.test(w) ? spin(w.slice(1, -1)) : `<span>${w}</span>`))
    .join(" ")}</p>
  <div class="facts">${does.notes
    .map((n, i) => `<div><h3>${n.t}</h3><p>${n.p}</p>${proof[i]}</div>`)
    .join("")}</div>
</section>

<section class="plans" id="plans">
  <h2>${plans.h2}</h2>
  <div class="plan">
    <h3>${plans.free.t}</h3><p>${plans.free.p}</p>
    <ul>${plans.free.list.map((x) => `<li>${x}</li>`).join("")}</ul>
    <a class="btn" href="#download">${plans.free.cta}</a>
  </div>
  <div class="plan plan-cloud">
    ${eyes}
    <h3>${plans.cloud.t}</h3><p>${plans.cloud.p}</p>
    <p class="price"><b>${plans.cloud.price}</b> ${plans.cloud.per}</p>
    <ul>${plans.cloud.list.map((x) => `<li>${x}</li>`).join("")}</ul>
    <a class="btn" href="${SUBSCRIBE}">${plans.cloud.cta}</a>
    <p class="note">${plans.cloud.note}</p>
  </div>
</section>

<section class="safe" id="safe">
  <h2>${safe.h2}</h2>
  <div class="ask">
    <h3>${safe.ask.t}</h3><p>${safe.ask.p}</p>
    <div class="confirm" id="confirm">
      ${eyes}
      <div class="confirm-q"><p class="confirm-t">${safe.card.t}</p><p class="confirm-p">${safe.card.p}<br>${safe.card.size}</p></div>
      <p class="confirm-done" role="status"></p>
      <div class="confirm-b"><button type="button" data-answer="deny">${safe.card.deny}</button><button type="button" data-answer="allow" class="solid">${safe.card.allow}</button></div>
    </div>
  </div>
  <button type="button" class="key" id="key" aria-label="${safe.work.key}"><i style="background-image:url(${assets.art}/key.webp)"></i></button>
  <div class="stop">
    <h3>${safe.stop.t}</h3><p>${safe.stop.p}</p>
    <div class="pill" id="pill">${eyes}<span id="pill-text" role="status">${safe.work.t}</span><b id="pill-count"></b><button type="button" id="pill-stop">${safe.work.stop}</button></div>
  </div>
</section>

<section class="download" id="download">
  <div class="dl-in" id="grow">
    <div class="dl-head">
      <h2>${download.h2} ${r("version")}</h2>
      <p class="lead">${download.from} ${r("date")}. <span id="fresh" role="status"></span></p>
    </div>
    <ul class="platforms">${Object.entries(download.platforms)
      .map(
        ([id, p]) =>
          `<li data-platform="${id}"><a href="/download/${id}"><i class="p-i">${/^mac/.test(id) ? marks.apple : marks.windows}</i><span class="p-t">${p.t}</span><span class="p-p">${p.p}, ${r(`file-${id}`)}</span>${down}</a></li>`,
      )
      .join("")}</ul>
    <div class="face" id="face" aria-hidden="true"><img src="${assets.art}/face.webp" alt="" width="2600" height="1000" loading="lazy">${eyes}</div>
  </div>
</section>

<section class="about">
  <div class="notes-wrap">
    <h3>${download.notes}</h3>
    <div class="notes" id="notes" lang="ru" data-release-html="notes">${notesHtml(releases)}</div>
    <button class="more" id="more" type="button" aria-controls="notes" aria-expanded="false" hidden>${download.more}</button>
  </div>
  <div>
    <h3>${download.history}</h3>
    <ul class="history" data-release-html="history">${historyHtml(releases, t.release, lang)}</ul>
    <p><a class="link" href="${REPO}/releases">${download.all}</a></p>
    <h3>${download.check}</h3>
    <p class="note">${download.checkText}</p>
    <p>${r("sha", "code")}</p>
  </div>
</section>
</main>

<footer class="footer">
  <nav aria-label="GitHub"><a href="${REPO}">${t.footer.source}</a><a href="${REPO}/blob/main/PRIVACY.md">${t.footer.privacy}</a><a href="${REPO}/issues/new">${t.footer.bug}</a><a href="${t.other.href}" hreflang="${t.other.lang}" lang="${t.other.lang}">${t.other.name}</a><a href="#top">${t.footer.top}</a></nav>
  <p class="note">${t.footer.license}</p>
</footer>

<script type="application/json" id="data">${JSON.stringify({ ...client, latest: releases[0].version }).replace(/</g, "\\u003c")}</script>
</body>
</html>
`;
}
