import { fields, historyHtml, notesHtml } from "./release-view.js";

const SITE = "https://jarvis-island-next.vercel.app";
const REPO = "https://github.com/Sansay411/App_JarvisIsland";
const mark = `<svg viewBox="0 0 64 64" aria-hidden="true"><rect width="64" height="64" rx="17" fill="#000"/><path d="M38.5 19.5V36a10.5 10.5 0 0 1-21 0" fill="none" stroke="#ffc700" stroke-width="9" stroke-linecap="round"/></svg>`;
const down = `<svg class="ico" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v11m0 0 5-5m-5 5-5-5M5 20h14"/></svg>`;
const eyes = `<span class="eyes" aria-hidden="true"><i></i><i></i></span>`;
export function page({ t, lang, releases, assets }) {
  const f = fields(releases, t.release, lang);
  const r = (key, tag = "span", cls = "") => `<${tag}${cls ? ` class="${cls}"` : ""} data-release="${key}">${f[key] ?? ""}</${tag}>`;
  const url = `${SITE}${lang === "ru" ? "/" : "/en/"}`;
  const { story, parts, phrases, ask, download } = t;
  const client = { lang, frames: assets.bee, release: t.release, hero: t.hero, fresh: download.fresh, card: ask.card };

  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>${t.title}</title>
<meta name="description" content="${t.description}">
<meta name="theme-color" content="#000000">
<link rel="canonical" href="${url}">
<link rel="alternate" hreflang="ru" href="${SITE}/">
<link rel="alternate" hreflang="en" href="${SITE}/en/">
<link rel="alternate" hreflang="x-default" href="${SITE}/">
<meta property="og:type" content="website">
<meta property="og:url" content="${url}">
<meta property="og:locale" content="${lang === "ru" ? "ru_RU" : "en_US"}">
<meta property="og:title" content="${t.title}">
<meta property="og:description" content="${t.description}">
<meta property="og:image" content="${SITE}${assets["share.png"]}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta name="twitter:card" content="summary_large_image">
<link rel="icon" type="image/svg+xml" href="${assets["icon.svg"]}">
<link rel="preload" href="${assets[lang === "ru" ? "onest-cyrillic.woff2" : "onest-latin.woff2"]}" as="font" type="font/woff2" crossorigin>
<link rel="preload" as="image" href="${assets.bee}/l/hero-000.webp" media="(min-width: 700px)" type="image/webp">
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
  <div class="stage-pin">
    <section class="story" id="story">
      <div class="lines" role="group">${story.steps.map((x, i) => `<${i ? "p" : "h2"} class="line">${x}</${i ? "p" : "h2"}>`).join("")}</div>
      <div class="app" id="app" aria-hidden="true">
        <div class="app-bar"><b>${story.app.title}</b><span>${story.app.share}</span><span class="target" id="target">${story.app.target}</span></div>
        <div class="app-body">
          <div class="app-side">${story.app.side.map((x, i) => `<span${i === 2 ? ' class="on"' : ""}>${x}</span>`).join("")}</div>
          <div class="app-doc"><div class="chart">${[38, 55, 47, 72, 64, 90].map((h) => `<i style="--v:${h}%"></i>`).join("")}</div><u></u><u></u><u></u></div>
        </div>
      </div>
      <svg class="trail" id="trail" aria-hidden="true"><path class="dots"/><path class="ring"/></svg>
      <canvas class="flyer" id="flyer" width="256" height="256" aria-hidden="true"></canvas>
    </section>
    <section class="hero" id="hero">
      <h1><span class="sr">${t.hero.h1}</span><span class="word" id="word" aria-hidden="true">JARVIS</span></h1>
      <div class="bee" id="bee"><img id="poster" src="${assets.bee}/l/hero-000.webp" srcset="${assets.bee}/s/hero-000.webp 800w, ${assets.bee}/l/hero-000.webp 1408w" sizes="(max-width: 699px) 160vw, 100vw" width="1408" height="880" alt="${t.hero.bee}" fetchpriority="high"><canvas id="dive" aria-hidden="true"></canvas></div>
      <div class="hero-foot" id="hero-foot">
        <div><p class="line-1">${t.hero.line}</p><p class="lead">${t.hero.lead}</p></div>
        <div class="get">
          <a class="btn" id="cta" href="/download/windows">${down}<span>${t.hero.cta}</span></a>
          <p class="meta">${r("meta")}<a href="#download">${t.hero.others}</a></p>
        </div>
      </div>
    </section>
    <div class="visor" id="visor" aria-hidden="true"><i></i><i></i></div>
  </div>
</div>

<section class="parts on-black" id="parts">
  <div class="parts-pin">
    <h2>${parts.h2}</h2>
    <div class="parts-view"><img src="${assets.bee}/l/parts-047.webp" loading="lazy" width="1700" height="850" alt=""><canvas id="apart" aria-hidden="true"></canvas></div>
    <svg class="leads" id="leads" aria-hidden="true">${parts.list.map(() => "<path/>").join("")}</svg>
    <ul id="labels">${parts.list.map((x) => `<li><h3>${x.t}</h3><p>${x.p}</p></li>`).join("")}</ul>
  </div>
</section>

<section class="phrases" id="phrases">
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
    <div class="scene" id="scene" data-scene="tile" role="img" aria-label="${phrases.scene.label}">
      <div class="s-island">${eyes}<b class="s-vol"><i></i></b><b class="s-time">25:00</b></div>
      <div class="win win-a"><div class="bar"><i></i><i></i></div><div class="code"><i></i><i></i><i></i><i></i><i></i><i></i><i></i></div></div>
      <div class="win win-b"><div class="bar"><i></i><i></i></div><div class="view"><div class="web"><div class="pic"></div><i></i><i></i>
        <div class="btns">${phrases.scene.buttons.map((b, i) => `<span${i === 2 ? ' class="third"' : ""}>${b}<em>${i + 1}</em></span>`).join("")}</div>
        <div class="pic two"></div><i></i><i></i><i></i></div></div></div>
    </div>
  </div>
</section>

<section class="ask" id="ask">
  <div><h2>${ask.h2}</h2><p class="lead">${ask.lead}</p></div>
  <div class="confirm" id="confirm">
    ${eyes}
    <div class="confirm-q"><p class="confirm-t">${ask.card.t}</p><p class="confirm-p">${ask.card.p}</p></div>
    <p class="confirm-done" role="status"></p>
    <div class="confirm-b"><button type="button" data-answer="deny">${ask.card.deny}</button><button type="button" data-answer="allow" class="solid">${ask.card.allow}</button></div>
  </div>
</section>

<section class="download" id="download">
  <div class="dl-head">
    <h2>${download.h2} ${r("version")}</h2>
    <p class="lead">${download.from} ${r("date")}. <span id="fresh" role="status"></span></p>
  </div>
  <img class="rest" src="${assets.bee}/l/rest-000.webp" srcset="${assets.bee}/s/rest-000.webp 800w, ${assets.bee}/l/rest-000.webp 1600w" sizes="(max-width: 899px) 130vw, 66vw" loading="lazy" width="1600" height="1000" alt="">
  <ul class="platforms">${Object.entries(download.platforms)
    .map(
      ([id, p]) =>
        `<li data-platform="${id}"><a href="/download/${id}"><span class="p-t">${p.t}</span><span class="p-p">${p.p}, ${r(`file-${id}`)}</span>${down}</a></li>`,
    )
    .join("")}</ul>
</section>

<section class="about on-black">
  <div class="dl-body">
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
  </div>
</section>
</main>

<footer class="footer on-black">
  <a class="f-mark" href="#top" aria-label="${t.footer.top}">${mark}</a>
  <nav aria-label="GitHub"><a href="${REPO}">${t.footer.source}</a><a href="${REPO}/blob/main/PRIVACY.md">${t.footer.privacy}</a><a href="${REPO}/issues/new">${t.footer.bug}</a><a href="${t.other.href}" hreflang="${t.other.lang}" lang="${t.other.lang}">${t.other.name}</a></nav>
  <p class="note">${t.footer.license}</p>
</footer>

<script type="application/json" id="data">${JSON.stringify({ ...client, latest: releases[0].version }).replace(/</g, "\\u003c")}</script>
</body>
</html>
`;
}
