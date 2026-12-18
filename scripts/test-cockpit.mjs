import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

// Run with node scripts/test-cockpit.mjs. Set CHROME to override the browser path.
// Render only the embedded markup, styles and translations. No bridge or network.
const read = file => readFileSync(new URL("../web/" + file, import.meta.url), "utf8");
const translations = read("app.js").split("function initLang")[0];
const markup = read("index.html")
  .replace('<link rel="stylesheet" href="./styles.css" />', () => "<style>" + read("styles.css") + "</style>")
  .split('<script src="./app.js">')[0];

function measure() {
  const results = [];
  const frame = document.createElement("iframe");
  document.body.append(frame);
  const sizes = [[940,680], [980,750], [1024,720], [1151,768], [1240,820],
    [1280,720], [1366,768], [1440,900], [1920,1080]];
  for (const [width, height] of sizes) {
    frame.width = width;
    frame.height = height;
    const doc = frame.contentDocument;
    doc.open();
    doc.write(markup);
    doc.close();
    const get = id => doc.getElementById(id);
    get("btnHud").classList.remove("hidden");
    for (const lang of ["en", "pt"]) {
      currentLang = lang;
      doc.querySelectorAll("[data-i18n]").forEach(el => { el.textContent = t(el.dataset.i18n); });
      for (const mode of ["zwift", "myshift", "local"]) {
        const zwift = mode === "zwift";
        get("cardMywhoosh").classList.toggle("hidden", zwift);
        get("cardMywhoosh").classList.toggle("is-wide", mode === "local");
        get("cardGear").classList.toggle("hidden", mode === "myshift");
        get("brandSubtitle").textContent = t(zwift ? "brandSubtitle" : "brandSubtitleMywhoosh");
        get("globalBadgeText").textContent = t(zwift ? "badgeTrainerOk" : "mwGlobalWaiting");
        for (const busy of [false, true]) {
          get("updateBadge").classList.toggle("hidden", !busy);
          get("updateBadgeText").textContent = "Update v0.3.0";
          get("weightForm").classList.toggle("is-auto", !busy);
          get("btnWeightSave").classList.toggle("hidden", !busy);
          get("btnRecordText").textContent = busy ? "REC 01:06:32 · 4788 pts" : "REC 01:06 · 66 pts";
          get("mwObcBadge").textContent = busy ? t("mwBadgeConnected", "MyWhoosh") : t("mwBadgeWaiting");
          const cards = [...doc.querySelectorAll(".cockpit-grid > .neu-card:not(.hidden)")];
          const nodes = [doc.body, doc.documentElement, ...cards, doc.querySelector(".topbar")];
          const fits = cards.length === (mode === "local" ? 5 : 4) && nodes.every(node => {
            const rect = node.getBoundingClientRect();
            return rect.height > 0 && rect.bottom <= height + 1 && rect.right <= width + 1 &&
              node.scrollHeight <= node.clientHeight + 1 && node.scrollWidth <= node.clientWidth + 1;
          });
          results.push({ width, height, mode, lang, busy, fits });
        }
      }
    }
  }
  document.body.textContent = JSON.stringify(results);
}

const dir = mkdtempSync(join(tmpdir(), "zwift-cockpit-"));
try {
  const file = join(dir, "layout.html");
  const source = JSON.stringify(markup).replaceAll("<", "\u003c");
  writeFileSync(file, '<!doctype html><body><script>' + translations +
    '\nconst markup=' + source + ';(' + measure.toString() + ')()</script>');
  const chrome = process.env.CHROME || (process.platform === "win32"
    ? "C:/Program Files/Google/Chrome/Application/chrome.exe" : "google-chrome");
  const output = execFileSync(chrome, ["--headless", "--disable-gpu", "--no-first-run",
    "--user-data-dir=" + dir, "--dump-dom", pathToFileURL(file).href],
    { encoding: "utf8", timeout: 30000, stdio: ["ignore", "pipe", "pipe"] });
  const results = JSON.parse(output.split("<body>")[1].split("</body>")[0]);
  const errors = results.filter(result => !result.fits);
  if (!results.length || errors.length) throw Error(JSON.stringify(errors));
  console.log(results.length + " cockpit layouts fit the viewport");
} finally {
  rmSync(dir, { recursive: true, force: true, maxRetries: 4 });
}
