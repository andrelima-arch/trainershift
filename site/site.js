const el = (id) => document.getElementById(id);

const REPO_URL = "https://github.com/andrelima-arch/zwift-ant";
const FALLBACK_EXE_URL = `${REPO_URL}/releases/latest/download/zwift-ant.exe`;
const FALLBACK_CHECKSUMS_URL = `${REPO_URL}/releases/latest/download/SHA256SUMS.txt`;
const GITHUB_LATEST_API = "https://api.github.com/repos/andrelima-arch/zwift-ant/releases/latest";

const I18N = {
  en: {
    pageTitle: "ZwiftANT — Native Virtual Shifting for ANT+ FE-C Smart Trainers",
    brandSubtitle: "ANT+ FE-C · Virtual Shifting",
    navHow: "How It Works",
    navSetup: "3-Step Setup",
    navDemo: "Demo & Web App",
    navDownload: "Download",
    navOpenCockpit: "Open Cockpit",
    langBtnTitle: "Switch language (EN / PT)",
    themeBtnTitle: "Toggle light / dark theme",
    badgeLocalPrivacy: "100% Local · Zero Telemetry · GPLv3",
    heroTitle: "Native Zwift Virtual Shifting for any ANT+ FE-C Smart Trainer",
    heroLead:
      "Single portable Rust executable that bridges your ANT+ FE-C smart trainer (and optional ANT+ HRM) to Zwift over local Direct Connect — unlocking all 24 virtual gears with Zwift Play, Zwift Click, or keyboard shortcuts.",
    ctaDownload: "Download zwift-ant.exe",
    ctaDownloadWithVer: (tag) => `Download ${tag} (.exe)`,
    ctaTryDemo: "Try Interactive Demo",
    ctaOpenApp: "Connect to Local Agent (/app/)",
    heroFootnote:
      "All ANT+ FE-C, Direct Connect, and BLE processing runs 100% locally on your PC. Nothing is sent to external servers.",
    showcaseCaption: "ZwiftANT Cockpit · Live Preview",
    showcaseChip: "24 Virtual Gears · 0.25×–4.00×",
    eyebrowArch: "100% Local Bridge Architecture",
    titleArch: "How ZwiftANT Works",
    subArch:
      "Runs alongside Zwift on the same Windows PC. Reads your ANT+ FE-C trainer over USB and exposes a native Direct Connect virtual-shifting trainer on localhost.",
    feat1Title: "Universal ANT+ FE-C + HRM",
    feat1Desc:
      "Works with any standard ANT+ FE-C smart trainer (Device Type 17) via ANT+ USB Stick 2 / USB-m, plus optional ANT+ heart rate monitor on Channel 1.",
    feat2Title: "Native Direct Connect (mDNS)",
    feat2Desc:
      "Advertises a Direct Connect trainer locally via Bonjour / mDNS with FTMS, Cycling Power, Heart Rate, and Zwift Virtual Shifting services.",
    feat3Title: "Real Virtual Shifting Physics",
    feat3Desc:
      "Power-equivalent grade translation across all 24 gears with continuous 0% crossing, aerodynamic drag, rider/bike weight sync, and soft trainer grade limits.",
    feat4Title: "Single Gear Ratio Factor",
    feat4Desc:
      "Leave your chain in one quiet, straight physical gear and tune a single global multiplier (0.25× to 4.00×) so gear 11 feels neutral on flat roads.",
    eyebrowTutorial: "Quick Start Guide",
    titleTutorial: "Up and Riding in 3 Steps",
    subTutorial: "Portable single binary — no installer, no account, and no cloud services required.",
    step1Title: "Download, Plug In & Launch ZwiftANT",
    step1Desc:
      "Place zwift-ant.exe in its own folder (it stores zwift-ant.json and logs/ locally), plug in your ANT+ USB dongle, run the app, and spin the pedals to wake your trainer until ANT+ USB and Smart Trainer FE-C turn green.",
    step2Title: "Pair the Network Trainer in Zwift",
    step2Desc:
      "In Zwift's Paired Devices screen, select KICKR CORE 0001 with the Wi-Fi / Network icon for Power, Cadence, and Controllable (and optional Heart Rate). Pair Zwift Play / Click directly inside Zwift Controls to keep steering, braking, menus, and the in-game gear HUD.",
    step3Title: "Shift Virtually & Calibrate Gear Ratio Factor",
    step3Desc:
      "Once paired, the top status turns green (Virtual Shifting Active). Shift gears 1–24 with Zwift Play / Click or keyboard arrows, tune your Gear Ratio Factor (0.25×–4.00×), and monitor live resistance as Zwift Grade + Gear Offset = Trainer Target.",
    eyebrowTry: "Try Right Now",
    titleTry: "Browser Demo & Hosted Web Cockpit",
    subTry:
      "Explore the exact cockpit interface directly in your browser — either with the built-in physics simulator or connected locally to your running zwift-ant.exe.",
    demoChip: "No Install · 100% Browser JS",
    demoCardTitle: "Interactive Cockpit Demo",
    demoCardDesc:
      "Test all 24 virtual gears, Gear Ratio Factor presets and slider, live SVG power curve, road gradients (Flat, Rolling, Climb, Descent), weight settings, and Light/Dark + EN/PT themes using the exact ZwiftANT physics engine running in pure JavaScript.",
    demoCardBtn: "Launch Interactive Demo",
    appChip: "Local Agent · 127.0.0.1:7878",
    appCardTitle: "Web Cockpit Connected Locally",
    appCardDesc:
      "Already running zwift-ant.exe (or zwift-ant.exe --headless) on your PC? Open the hosted cockpit at /app/ to control gears, calibration, and live telemetry over local loopback HTTP + WebSocket — with zero data leaving your computer.",
    appCardBtn: "Open Web Cockpit (/app/)",
    eyebrowDownload: "Latest Release",
    titleDownload: "Download ZwiftANT for Windows",
    subDownload:
      "Free and open-source under GPLv3. Direct binaries built automatically via GitHub Actions from public source code.",
    lblReleaseTag: "Current Version",
    linkReleaseNotes: "Release notes ↗",
    btnDownloadExe: "Download zwift-ant.exe",
    btnDownloadZip: "Portable .zip",
    smartScreenTitle: "Windows SmartScreen Notice",
    smartScreenTag: "Unsigned Open-Source Binary",
    smartScreenBody:
      'Because ZwiftANT is an independent open-source binary without a commercial code-signing certificate, Windows Defender SmartScreen may show "Unknown publisher" on first launch. Click More info → Run anyway, verify the SHA-256 hash against SHA256SUMS.txt, or compile directly from source with cargo build --release.',
    btnCopy: "Copy",
    btnCopied: "Copied!",
    eyebrowReqs: "System Requirements & Scope",
    titleReqs: "What You Need",
    reqOs: "Windows 10 or Windows 11 (64-bit) — native WebView2 desktop window, TUI, and headless web modes.",
    reqDongle: "ANT+ USB dongle (USB Stick 2 / USB-m, 0x0FCF:0x1008 or 0x1009) with libusb0 or WinUSB (Zadig) driver.",
    reqTrainer: "Any ANT+ FE-C smart trainer (Device Type 17), plus optional ANT+ Heart Rate Monitor.",
    reqBonjour: "Bonjour (already installed by Zwift on Windows; built-in mdns-sd acts as fallback).",
    scopeTitle: "Scope Notes",
    scopeBody:
      "Built for Simulation + Virtual Shifting. ERG mode (structured workout target watts) and Bluetooth-only trainers (without ANT+ FE-C) are not supported.",
    footerReleases: "Releases",
    footerLicense: "GPLv3 License",
    footerDemo: "Interactive Demo",
    footerApp: "Web Cockpit",
    footerDisclaimer:
      "ZwiftANT is an independent open-source community project and is not affiliated with, endorsed by, or associated with Zwift, Wahoo Fitness, Garmin, or ANT+. All trademarks belong to their respective owners.",
    heroBadgeFmt: (tag) => `${tag} · Windows 10/11`,
  },
  pt: {
    pageTitle: "ZwiftANT — Marcha Virtual Nativa para Smart Trainers ANT+ FE-C",
    brandSubtitle: "ANT+ FE-C · Marcha Virtual",
    navHow: "Como Funciona",
    navSetup: "Tutorial 3 Passos",
    navDemo: "Demo & App Web",
    navDownload: "Download",
    navOpenCockpit: "Abrir Cockpit",
    langBtnTitle: "Alternar idioma (PT / EN)",
    themeBtnTitle: "Alternar tema claro / escuro",
    badgeLocalPrivacy: "100% Local · Zero Telemetria · GPLv3",
    heroTitle: "Marcha Virtual nativa do Zwift em qualquer Smart Trainer ANT+ FE-C",
    heroLead:
      "Executável único e portátil em Rust que conecta seu smart trainer ANT+ FE-C (e cinta cardíaca ANT+ opcional) ao Zwift via Direct Connect local — liberando as 24 marchas virtuais com Zwift Play, Zwift Click ou atalhos de teclado.",
    ctaDownload: "Baixar zwift-ant.exe",
    ctaDownloadWithVer: (tag) => `Baixar ${tag} (.exe)`,
    ctaTryDemo: "Testar Demo Interativa",
    ctaOpenApp: "Conectar ao Agente Local (/app/)",
    heroFootnote:
      "Todo o processamento de ANT+ FE-C, Direct Connect e BLE roda 100% local no seu PC. Nenhum dado sai para servidores externos.",
    showcaseCaption: "Cockpit ZwiftANT · Prévia ao Vivo",
    showcaseChip: "24 Marchas Virtuais · 0.25×–4.00×",
    eyebrowArch: "Arquitetura 100% Local",
    titleArch: "Como o ZwiftANT Funciona",
    subArch:
      "Roda junto com o Zwift no mesmo PC Windows. Lê seu rolo ANT+ FE-C via USB e anuncia um rolo Direct Connect nativo com marcha virtual na rede local.",
    feat1Title: "ANT+ FE-C Universal + HRM",
    feat1Desc:
      "Compatível com qualquer smart trainer ANT+ FE-C (Device Type 17) via dongle ANT+ USB Stick 2 / USB-m, mais monitor cardíaco ANT+ opcional no Canal 1.",
    feat2Title: "Direct Connect Nativo (mDNS)",
    feat2Desc:
      "Anuncia o rolo localmente via Bonjour / mDNS com FTMS, Cycling Power, Heart Rate e o serviço nativo de Marcha Virtual do Zwift.",
    feat3Title: "Física Real de Marcha Virtual",
    feat3Desc:
      "Tradução de inclinação por equivalência de potência nas 24 marchas com transição contínua em 0%, arrasto aerodinâmico, peso sincronizado e limites suaves do rolo.",
    feat4Title: "Fator Único de Gear Ratio",
    feat4Desc:
      "Deixe a corrente em uma marcha física silenciosa/alinhada e ajuste um único multiplicador global (0.25× a 4.00×) para a marcha 11 ficar neutra no plano.",
    eyebrowTutorial: "Guia Rápido",
    titleTutorial: "Pronto para Pedalar em 3 Passos",
    subTutorial: "Binário único portátil — sem instalador, sem conta e sem serviços na nuvem.",
    step1Title: "Baixe, plugue o ANT+ e abra o ZwiftANT",
    step1Desc:
      "Coloque o zwift-ant.exe em uma pasta própria (onde ele guarda zwift-ant.json e logs/), plugue seu dongle ANT+ USB, abra o app e dê algumas pedaladas até ANT+ USB e Smart Trainer FE-C ficarem verdes.",
    step2Title: "Pareie o rolo de rede dentro do Zwift",
    step2Desc:
      "Na tela Dispositivos Pareados do Zwift, selecione KICKR CORE 0001 com o ícone de Wi-Fi / Rede em Potência, Cadência e Controlável (e opcionalmente Cardíaco). Pareie o Zwift Play / Click direto em Controles do Zwift para manter direção, freio, menus e HUD.",
    step3Title: "Troque marchas virtuais e calibre o Fator",
    step3Desc:
      "Ao parear, o selo no topo fica verde (Marcha Virtual Ativa). Troque as 24 marchas pelo Zwift Play / Click ou setas do teclado, calibre o Fator de Gear Ratio (0.25×–4.00×) e acompanhe Pista Zwift + Ajuste Marcha = Alvo Rolo em tempo real.",
    eyebrowTry: "Experimente Agora",
    titleTry: "Demo no Navegador & Cockpit Web Hospedado",
    subTry:
      "Explore a interface exata do cockpit direto no navegador — seja com o simulador físico embutido ou conectado localmente ao seu zwift-ant.exe.",
    demoChip: "Sem Instalar · 100% JS no Navegador",
    demoCardTitle: "Demo Interativa do Cockpit",
    demoCardDesc:
      "Teste as 24 marchas virtuais, presets e slider de Gear Ratio Factor, curva SVG de potência, perfis de pista (Plano, Ondulado, Subida, Descida), peso e temas Claro/Escuro + EN/PT usando o motor físico exato do ZwiftANT em JavaScript puro.",
    demoCardBtn: "Abrir Demo Interativa",
    appChip: "Agente Local · 127.0.0.1:7878",
    appCardTitle: "Cockpit Web Conectado Localmente",
    appCardDesc:
      "Já está rodando o zwift-ant.exe (ou zwift-ant.exe --headless) no seu PC? Abra o cockpit hospedado em /app/ para controlar marchas, calibragem e telemetria via HTTP + WebSocket local — sem nenhum dado sair do seu computador.",
    appCardBtn: "Abrir Cockpit Web (/app/)",
    eyebrowDownload: "Última Versão",
    titleDownload: "Baixar ZwiftANT para Windows",
    subDownload:
      "Gratuito e open-source sob licença GPLv3. Executáveis compilados automaticamente pelo GitHub Actions a partir do código público.",
    lblReleaseTag: "Versão Atual",
    linkReleaseNotes: "Notas da versão ↗",
    btnDownloadExe: "Baixar zwift-ant.exe",
    btnDownloadZip: "Pacote .zip portátil",
    smartScreenTitle: "Aviso do Windows SmartScreen",
    smartScreenTag: "Binário Open-Source sem Assinatura Comercial",
    smartScreenBody:
      'Por ser um projeto open-source independente sem certificado comercial pago, o Windows Defender SmartScreen pode exibir "Editor desconhecido" na primeira execução. Clique em Mais informações → Executar assim mesmo, confira o hash SHA-256 em SHA256SUMS.txt ou compile do código-fonte com cargo build --release.',
    btnCopy: "Copiar",
    btnCopied: "Copiado!",
    eyebrowReqs: "Requisitos e Escopo",
    titleReqs: "O que você precisa",
    reqOs: "Windows 10 ou Windows 11 (64 bits) — janela desktop nativa WebView2, modo TUI e modo web headless.",
    reqDongle: "Dongle ANT+ USB (USB Stick 2 / USB-m, 0x0FCF:0x1008 ou 0x1009) com driver libusb0 ou WinUSB (Zadig).",
    reqTrainer: "Qualquer smart trainer ANT+ FE-C (Device Type 17), mais monitor cardíaco ANT+ opcional.",
    reqBonjour: "Bonjour (já instalado pelo próprio Zwift no Windows; mdns-sd embutido atua como fallback).",
    scopeTitle: "Notas de Escopo",
    scopeBody:
      "Focado em Simulação + Marcha Virtual. Modo ERG (treinos por watts fixos) e rolos somente Bluetooth (sem ANT+ FE-C) não são suportados.",
    footerReleases: "Releases",
    footerLicense: "Licença GPLv3",
    footerDemo: "Demo Interativa",
    footerApp: "Cockpit Web",
    footerDisclaimer:
      "O ZwiftANT é um projeto independente da comunidade, sem afiliação, patrocínio ou vínculo com Zwift, Wahoo Fitness, Garmin ou ANT+. Todas as marcas pertencem aos seus respectivos proprietários.",
    heroBadgeFmt: (tag) => `${tag} · Windows 10/11`,
  },
};

let currentLang = "en";
let currentTheme = "light";
let releaseMeta = {
  tag: "v0.2.1",
  version: "0.2.1",
  publishedAt: "",
  exeUrl: FALLBACK_EXE_URL,
  zipUrl: `${REPO_URL}/releases/download/v0.2.1/zwift-ant-v0.2.1-windows-x64.zip`,
  checksumsUrl: FALLBACK_CHECKSUMS_URL,
  releaseUrl: `${REPO_URL}/releases/latest`,
};

function t(key, ...args) {
  const dict = I18N[currentLang] || I18N.en;
  const val = dict[key];
  return typeof val === "function" ? val(...args) : val;
}

function safeRepoUrl(url, fallback) {
  if (typeof url === "string" && url.startsWith(`${REPO_URL}/`)) {
    return url;
  }
  return fallback;
}

function updateThemedImages() {
  const lang = currentLang === "pt" ? "pt" : "en";
  const theme = currentTheme === "dark" ? "dark" : "light";

  const imgCockpit = el("imgCockpit");
  const imgArch = el("imgArchitecture");
  const imgStep1 = el("imgStep1");
  const imgStep2 = el("imgStep2");
  const imgStep3 = el("imgStep3");

  if (imgCockpit) imgCockpit.src = `./images/cockpit-${lang}-${theme}.png`;
  if (imgArch) imgArch.src = `./images/architecture-${lang}-${theme}.svg`;
  if (imgStep1) imgStep1.src = `./images/tutorial-step1-${lang}-${theme}.png`;
  if (imgStep2) imgStep2.src = `./images/tutorial-step2-${lang}.svg`;
  if (imgStep3) imgStep3.src = `./images/tutorial-step3-${lang}-${theme}.png`;
}

function renderReleaseMeta() {
  const tag = releaseMeta.tag || `v${releaseMeta.version || "0.2.0"}`;
  const heroBadge = el("heroVersionBadge");
  if (heroBadge) heroBadge.textContent = t("heroBadgeFmt", tag);

  const heroBtn = el("btnHeroDownload");
  const heroBtnText = el("btnHeroDownloadText");
  if (heroBtn) heroBtn.href = releaseMeta.exeUrl;
  if (heroBtnText) heroBtnText.textContent = t("ctaDownloadWithVer", tag);

  const dlVer = el("dlVersionValue");
  const dlDate = el("dlPublishedDate");
  const linkNotes = el("linkReleaseNotes");
  const btnExe = el("btnDlExe");
  const btnZip = el("btnDlZip");
  const btnChecksums = el("btnDlChecksums");

  if (dlVer) dlVer.textContent = tag;
  if (dlDate) {
    dlDate.textContent = releaseMeta.publishedAt
      ? `Windows x64 · ${releaseMeta.publishedAt}`
      : "Windows x64";
  }
  if (linkNotes) linkNotes.href = releaseMeta.releaseUrl;
  if (btnExe) btnExe.href = releaseMeta.exeUrl;
  if (btnZip) {
    if (releaseMeta.zipUrl) {
      btnZip.href = releaseMeta.zipUrl;
      btnZip.classList.remove("hidden");
    } else {
      btnZip.classList.add("hidden");
    }
  }
  if (btnChecksums) {
    if (releaseMeta.checksumsUrl) {
      btnChecksums.href = releaseMeta.checksumsUrl;
      btnChecksums.classList.remove("hidden");
    } else {
      btnChecksums.classList.add("hidden");
    }
  }
}

function applyLang(lang) {
  currentLang = lang === "pt" ? "pt" : "en";
  localStorage.setItem("zwiftant-lang", currentLang);
  document.documentElement.lang = currentLang === "pt" ? "pt-BR" : "en";
  document.title = t("pageTitle");

  const btnLang = el("btnLang");
  if (btnLang) btnLang.textContent = currentLang.toUpperCase();

  document.querySelectorAll("[data-i18n]").forEach((node) => {
    const val = t(node.dataset.i18n);
    if (val !== undefined) node.textContent = val;
  });

  document.querySelectorAll("[data-i18n-title]").forEach((node) => {
    const val = t(node.dataset.i18nTitle);
    if (val !== undefined) node.title = val;
  });

  updateThemedImages();
  renderReleaseMeta();
}

function applyTheme(theme) {
  currentTheme = theme === "dark" ? "dark" : "light";
  document.documentElement.setAttribute("data-theme", currentTheme);
  localStorage.setItem("zwiftant-theme", currentTheme);
  el("iconMoon")?.classList.toggle("hidden", currentTheme === "dark");
  el("iconSun")?.classList.toggle("hidden", currentTheme !== "dark");
  updateThemedImages();
}

function initPreferences() {
  const savedTheme = localStorage.getItem("zwiftant-theme");
  if (savedTheme === "dark" || savedTheme === "light") {
    applyTheme(savedTheme);
  } else {
    const prefersDark =
      typeof window.matchMedia === "function" &&
      window.matchMedia("(prefers-color-scheme: dark)").matches;
    applyTheme(prefersDark ? "dark" : "light");
  }

  const savedLang = localStorage.getItem("zwiftant-lang");
  if (savedLang === "pt" || savedLang === "en") {
    applyLang(savedLang);
  } else {
    const browserLang = (navigator.language || "en").toLowerCase();
    applyLang(browserLang.startsWith("pt") ? "pt" : "en");
  }
}

function parseSemver(raw) {
  const m = String(raw || "")
    .trim()
    .match(/^v?(\d+)\.(\d+)\.(\d+)/);
  if (!m) return null;
  return [Number(m[1]), Number(m[2]), Number(m[3])];
}

function isAtLeastVersion(candidate, baseline) {
  const a = parseSemver(candidate);
  const b = parseSemver(baseline);
  if (!a || !b) return false;
  for (let i = 0; i < 3; i++) {
    if (a[i] !== b[i]) return a[i] > b[i];
  }
  return true;
}

async function fetchJsonWithTimeout(url, timeoutMs) {
  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  const timer = controller ? setTimeout(() => controller.abort(), timeoutMs) : null;
  try {
    const res = await fetch(url, {
      cache: "no-store",
      signal: controller ? controller.signal : undefined,
    });
    if (!res.ok) return null;
    return await res.json();
  } catch (_) {
    return null;
  } finally {
    if (timer) clearTimeout(timer);
  }
}

async function loadReleaseMetadata() {
  // 1. Primeiro lê o version.json estático (rápido e imune ao rate limit da API do GitHub)
  const localMeta = await fetchJsonWithTimeout("./version.json", 2500);
  if (localMeta && (localMeta.tag || localMeta.version)) {
    const tag = localMeta.tag || `v${localMeta.version}`;
    releaseMeta = {
      tag,
      version: String(localMeta.version || tag).replace(/^v/i, ""),
      publishedAt: String(localMeta.published_at || "").slice(0, 10),
      exeUrl: safeRepoUrl(localMeta.download_exe_url, FALLBACK_EXE_URL),
      zipUrl: safeRepoUrl(localMeta.download_zip_url, ""),
      checksumsUrl: safeRepoUrl(localMeta.checksums_url, FALLBACK_CHECKSUMS_URL),
      releaseUrl: safeRepoUrl(localMeta.release_url, `${REPO_URL}/releases/latest`),
    };
    renderReleaseMeta();
  }

  // 2. Consulta a API pública releases/latest para refletir releases futuras automaticamente
  const gh = await fetchJsonWithTimeout(GITHUB_LATEST_API, 3500);
  if (gh && typeof gh.tag_name === "string" && isAtLeastVersion(gh.tag_name, releaseMeta.version)) {
    const assets = Array.isArray(gh.assets) ? gh.assets : [];
    const exeAsset = assets.find((a) => String(a?.name || "").toLowerCase() === "zwift-ant.exe");
    const zipAsset = assets.find((a) => String(a?.name || "").toLowerCase().endsWith(".zip"));
    const sumAsset = assets.find((a) => String(a?.name || "").toLowerCase() === "sha256sums.txt");

    releaseMeta = {
      tag: gh.tag_name,
      version: gh.tag_name.replace(/^v/i, ""),
      publishedAt: String(gh.published_at || "").slice(0, 10),
      exeUrl: safeRepoUrl(exeAsset?.browser_download_url, FALLBACK_EXE_URL),
      zipUrl: safeRepoUrl(zipAsset?.browser_download_url, releaseMeta.zipUrl),
      checksumsUrl: safeRepoUrl(sumAsset?.browser_download_url, releaseMeta.checksumsUrl),
      releaseUrl: safeRepoUrl(gh.html_url, `${REPO_URL}/releases/latest`),
    };
    renderReleaseMeta();
  }
}

el("btnLang")?.addEventListener("click", () => {
  applyLang(currentLang === "pt" ? "en" : "pt");
});

el("btnTheme")?.addEventListener("click", () => {
  applyTheme(currentTheme === "dark" ? "light" : "dark");
});

el("btnCopyHashCmd")?.addEventListener("click", async () => {
  const btn = el("btnCopyHashCmd");
  const cmd = el("hashCmd")?.textContent || "";
  if (!btn || !cmd) return;
  try {
    await navigator.clipboard.writeText(cmd);
    btn.textContent = t("btnCopied");
    setTimeout(() => {
      btn.textContent = t("btnCopy");
    }, 1500);
  } catch (_) {}
});

initPreferences();
loadReleaseMetadata();
