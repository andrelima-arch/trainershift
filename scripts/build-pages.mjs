import fs from "node:fs";
import path from "node:path";

const ROOT = process.cwd();
const OUT = path.join(ROOT, "_site");

function ensureDir(dir) {
  fs.mkdirSync(dir, { recursive: true });
}

function copyFile(src, dest) {
  ensureDir(path.dirname(dest));
  fs.copyFileSync(src, dest);
}

function copyDir(srcDir, destDir) {
  ensureDir(destDir);
  for (const entry of fs.readdirSync(srcDir, { withFileTypes: true })) {
    const srcPath = path.join(srcDir, entry.name);
    const destPath = path.join(destDir, entry.name);
    if (entry.isDirectory()) {
      copyDir(srcPath, destPath);
    } else if (entry.isFile()) {
      copyFile(srcPath, destPath);
    }
  }
}

function assertReplace(source, needle, replacement, label) {
  if (!source.includes(needle)) {
    throw new Error(`Expected marker ${JSON.stringify(needle)} not found while building ${label}`);
  }
  return source.replace(needle, replacement);
}

// 1. Clean output directory
fs.rmSync(OUT, { recursive: true, force: true });
ensureDir(OUT);

// 2. Landing page static files
for (const name of ["index.html", "styles.css", "site.js", "favicon.svg", "version.json"]) {
  copyFile(path.join(ROOT, "site", name), path.join(OUT, name));
}
fs.writeFileSync(path.join(OUT, ".nojekyll"), "", "utf8");

// Validate version.json syntax
const versionData = JSON.parse(fs.readFileSync(path.join(OUT, "version.json"), "utf8"));
if (!versionData.version || !versionData.tag) {
  throw new Error("site/version.json must define 'version' and 'tag'");
}

// 3. Copy docs/images -> _site/images
copyDir(path.join(ROOT, "docs", "images"), path.join(OUT, "images"));

// 4. Build _site/demo/ from web/ + site/demo/ (single source of truth)
const webIndexRaw = fs.readFileSync(path.join(ROOT, "web", "index.html"), "utf8");
let demoIndexHtml = assertReplace(
  webIndexRaw,
  "</head>",
  '  <link rel="icon" type="image/svg+xml" href="./favicon.svg" />\n  <link rel="stylesheet" href="./demo.css" />\n</head>',
  "_site/demo/index.html (<head>)"
);
demoIndexHtml = assertReplace(
  demoIndexHtml,
  '<script src="./app.js"></script>',
  '<script src="./demo-sim.js"></script>\n  <script src="./app.js"></script>',
  "_site/demo/index.html (<script>)"
);

ensureDir(path.join(OUT, "demo"));
fs.writeFileSync(path.join(OUT, "demo", "index.html"), demoIndexHtml, "utf8");
copyFile(path.join(ROOT, "web", "styles.css"), path.join(OUT, "demo", "styles.css"));
copyFile(path.join(ROOT, "web", "app.js"), path.join(OUT, "demo", "app.js"));
copyFile(path.join(ROOT, "web", "zones.js"), path.join(OUT, "demo", "zones.js"));
copyFile(path.join(ROOT, "site", "demo", "demo.css"), path.join(OUT, "demo", "demo.css"));
copyFile(path.join(ROOT, "site", "demo", "demo-sim.js"), path.join(OUT, "demo", "demo-sim.js"));
copyFile(path.join(ROOT, "site", "favicon.svg"), path.join(OUT, "demo", "favicon.svg"));

// 6. Verify all expected themed/localized assets exist
const expectedImages = [
  "cockpit-en-light.png",
  "cockpit-en-dark.png",
  "cockpit-pt-light.png",
  "cockpit-pt-dark.png",
  "architecture-en-light.svg",
  "architecture-en-dark.svg",
  "architecture-pt-light.svg",
  "architecture-pt-dark.svg",
  "tutorial-step1-en-light.png",
  "tutorial-step1-en-dark.png",
  "tutorial-step1-pt-light.png",
  "tutorial-step1-pt-dark.png",
  "tutorial-step2-en.svg",
  "tutorial-step2-pt.svg",
  "tutorial-step3-en-light.png",
  "tutorial-step3-en-dark.png",
  "tutorial-step3-pt-light.png",
  "tutorial-step3-pt-dark.png",
  "hud-en.png",
  "hud-pt.png",
  "signal-en-light.png",
  "signal-en-dark.png",
  "signal-pt-light.png",
  "signal-pt-dark.png",
];

// Every screenshot the READMEs point to must exist (scripts/capture-docs.mjs regenerates them).
for (const readme of ["README.md", "README.pt-BR.md"]) {
  const text = fs.readFileSync(path.join(ROOT, readme), "utf8");
  for (const [, img] of text.matchAll(/docs\/images\/([\w.-]+)/g)) {
    if (!fs.existsSync(path.join(ROOT, "docs", "images", img))) {
      throw new Error(`${readme} references a missing image: docs/images/${img}`);
    }
  }
}

for (const img of expectedImages) {
  const full = path.join(OUT, "images", img);
  if (!fs.existsSync(full)) {
    throw new Error(`Missing expected image asset: ${full}`);
  }
}

console.log(`Built GitHub Pages artifact in ${OUT} (${expectedImages.length} images, /demo/, version ${versionData.tag}).`);
