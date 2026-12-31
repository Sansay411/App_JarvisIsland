// Release data -> text and HTML. Runs in the build and again in the browser
// when /api/releases knows something newer than the page.
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

export const formatSize = (bytes, t) => (bytes ? `${Math.round(bytes / 1e6)} ${t.mb}` : "");
export const formatDate = (iso, lang) =>
  iso
    ? new Intl.DateTimeFormat(lang === "ru" ? "ru-RU" : "en-GB", {
        day: "numeric",
        month: "long",
        year: "numeric",
        timeZone: "UTC",
      })
        .format(new Date(iso))
        .replace(" г.", "")
    : "";

/** Values for every [data-release="key"] on the page. */
export function fields([latest], t, lang) {
  const size = formatSize(latest.files.windows.size, t);
  const out = {
    version: latest.version,
    date: formatDate(latest.date, lang),
    meta: [`${t.version} ${latest.version}`, size, t.free].filter(Boolean).join(", "),
    sha: latest.files.windows.sha256 ?? t.shaElsewhere,
  };
  for (const [platform, file] of Object.entries(latest.files)) {
    out[`file-${platform}`] = [file.name.split(".").pop().toUpperCase(), formatSize(file.size, t)].filter(Boolean).join(", ");
  }
  return out;
}

export function notesHtml([latest]) {
  return latest.notes
    .map(
      (s) =>
        `<section>${s.title ? `<h4>${esc(s.title)}</h4>` : ""}<ul>${s.items
          .map((i) => `<li>${i.lead ? `<strong>${esc(i.lead)}</strong> ` : ""}${esc(i.text)}</li>`)
          .join("")}</ul></section>`,
    )
    .join("");
}

export function historyHtml(releases, t, lang) {
  return releases
    .slice(1)
    .map(
      (r) =>
        `<li><a href="${esc(r.url)}"><b>${esc(r.version)}</b><time datetime="${esc(r.date)}">${formatDate(r.date, lang)}</time><span>${esc(
          r.notes
            .slice(0, 3)
            .map((s) => s.title)
            .filter(Boolean)
            .join(", "),
        )}</span></a></li>`,
    )
    .join("");
}
