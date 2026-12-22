const el = (id) => document.getElementById(id);

const I18N = {
  pt: {
    pageTitle: "TrainerShift — Marcha Virtual",
    brandSubtitle: "ANT+ FE-C · Marcha Virtual",
    brandSubtitleMywhoosh: "ANT+ FE-C · MyWhoosh (OpenBikeControl)",
    platformSwitchTitle: "Trocar motor de plataforma (Zwift ou MyWhoosh)",
    eyebrowMywhoosh: "OpenBikeControl · mDNS/TCP",
    titleMywhoosh: "MyWhoosh & Zwift Play",
    mwLblService: "Serviço",
    mwLblLastAction: "Último comando",
    mwLblBattery: "Bateria",
    mwLblLiveMonitor: "Entradas ao vivo do Zwift Play",
    mwLblShiftMode: "Marcha Virtual",
    mwModeMyshift: "MyShift (MyWhoosh)",
    mwModeLocal: "Marcha Local (24v)",
    mwLblDirconFtms: "Ponte Rolo ANT+",
    mwDirconSwitchTitle:
      "Desligado: libera o dongle ANT+ USB para o MyWhoosh parear Rolo + Monitor Cardíaco nativamente (recomendado com MyShift). Ligado: TrainerShift assume o dongle ANT+ e expõe o rolo via DirCon FTMS (necessário para Marcha Local 24v).",
    antReleasedMywhoosh: "Liberado para o MyWhoosh (pareie Rolo + HRM via ANT+)",
    trainerDirectMywhoosh: "Gerenciado diretamente pelo MyWhoosh (ANT+/BLE)",
    hrmDirectMywhoosh: "Pareie a cinta diretamente no MyWhoosh (ANT+/BLE)",
    mwBadgeConnected: (app) => (app ? `Conectado · ${app}` : "OpenBikeControl Conectado"),
    mwBadgeWaiting: "Aguardando MyWhoosh...",
    mwGlobalReady: "MyWhoosh + Zwift Play Prontos",
    mwGlobalObcOk: "MyWhoosh Conectado · Pareie Zwift Play",
    mwGlobalBleOk: "Zwift Play OK · Aguardando MyWhoosh",
    mwGlobalWaiting: "Modo MyWhoosh · Aguardando conexões",
    lblMywhooshGrade: "Pista MyWhoosh",
    offsetMyshift: "MyShift",
    devMywhoosh: "MyWhoosh (OpenBikeControl)",
    devBleMywhoosh: "Zwift Play / Click (BLE)",
    rowBleTitleMywhoosh:
      "Conecte seu Zwift Play aqui via BLE para enviar marchas, direção, freio e menus ao MyWhoosh pelo OpenBikeControl.",
    bleHintMywhoosh: "Conecte o Zwift Play via BLE para controlar o MyWhoosh",
    mywhooshObcConnected: (app, name, ftms) =>
      `${app || "MyWhoosh"} conectado (${name})${ftms ? " · Rolo FTMS ativo" : ""}`,
    mywhooshObcWaiting: (name, port, ftms) =>
      `Anunciando "${name}" (porta ${port || "..."}) · abra OpenBikeControl no MyWhoosh${ftms ? " · Rolo FTMS ativo" : ""}`,
    tabCockpitTitle: "Cockpit (Tecla 1)",
    tabLogsTitle: "Logs em tempo real (Tecla 2)",
    initializing: "Inicializando...",
    hudShow: "Mostrar HUD", hudHide: "Ocultar HUD", hudError: "Não foi possível abrir o HUD.",
    hudBar: "Barra discreta", hudCompact: "Compacto", hudAlpha: "Opacidade",
    hudGear: "Marcha", hudGrade: "Inclinação",
    hudLayoutLabel: "Formato",
    hudLock: "Travar posição e passar os cliques para o jogo",
    eyebrowSignal: "ANT+ · últimos 30 s",
    titleSignal: "Saúde do sinal",
    btnSignalReset: "Zerar",
    sigTrainer: "Rolo (FE-C)",
    sigHrm: "Monitor cardíaco (HRM)",
    sigCommands: "Comandos ao rolo",
    sigFilters: "Filtros de potência (sessão)",
    sigLoss: "Perda de pacotes",
    sigRate: "Taxa recebida",
    sigLast: "Último pacote",
    sigSearches: "Quedas de sincronia",
    sigRestarts: "Reinícios do dongle",
    sigAcked: "Confirmados / falhas",
    sigAck: "Confirmação (mediana · máx.)",
    sigShift: "Marcha/inclinação → rolo",
    sigZero: "0 W isolado segurado",
    sigAccum: "Recuperado por energia acumulada",
    sigFrozen: "Buffer congelado zerado",
    sigQuality: { good: "Bom", fair: "Instável", poor: "Ruim", none: "Sem dados" },
    sigSummary: (q) => `Sinal do rolo: ${q}`,
    sigSim: "Simulador ativo · sem rádio ANT+",
    sigDemo: "Prévia sem hardware",
    sigAgo: (s) => `há ${s < 10 ? s.toFixed(1) : Math.round(s)} s`,
    secZones: "Zonas de treino",
    hintZones:
      "Colore a potência (as seis zonas do Zwift, % do FTP) e a frequência cardíaca (cinco zonas, % da FC máxima) no HUD e no cockpit. Deixe 0 para desligar.",
    lblFtp: "FTP (50 a 600)",
    lblMaxHr: "FC máxima (100 a 230)",
    useZwiftFtp: (w) => `Usar ${w} W do Zwift`,
    secGlobalShift: "Marcha com o jogo em primeiro plano",
    hintGlobalShift:
      "Troque marcha pelo teclado, controle remoto ou gamepad com o Zwift em foco. As teclas de marcha só deixam de chegar ao jogo quando trocam a marcha.",
    gsKeyboard: "Teclado e controles remotos",
    gsGamepad: "Gamepad (Xbox / XInput)",
    gsGameOnly: "Só com Zwift ou MyWhoosh em primeiro plano",
    gsUpKey: "Tecla para subir marcha",
    gsDownKey: "Tecla para descer marcha",
    gsPadUp: "Gamepad: subir marcha",
    gsPadDown: "Gamepad: descer marcha",
    gsPress: "Pressione uma tecla… (Esc cancela)",
    gsStatus: (kb, pad) =>
      `Teclado: ${kb ? "ativo" : "indisponível"} · Gamepad: ${pad ? `conectado (${pad})` : "não encontrado"}`,
    recordBtnTitle: "Gravar log de treino em JSONL (Tecla L)",
    recordWorkout: "Gravar Treino",
    langBtnTitle: "Alternar idioma (PT / EN)",
    settingsBtnTitle: "Configurações do rolo e ponte (Tecla ,)",
    themeBtnTitle: "Alternar tema claro / escuro",
    eyebrowDrivetrain: "Transmissão Virtual",
    titleVirtualGear: "Marcha Virtual",
    shiftDownTitle: "Descer marcha (← ou [)",
    shiftUpTitle: "Subir marcha (→ ou ])",
    of24: "de 24",
    lblFactor: "Fator",
    lblRatio: "Relação",
    gearEasy: "1 · Leve",
    keyboardArrows: "Teclado: <kbd>←</kbd> <kbd>→</kbd>",
    gearHard: "24 · Pesada",
    eyebrowCalibration: "Calibragem Global",
    titleGearFactor: "Fator de Gear Ratio",
    scaleLighter: "0.25× Mais leve",
    keysUpDown: "Teclas <kbd>↑</kbd> <kbd>↓</kbd>",
    scaleHeavier: "4.00× Mais pesado",
    customFactorPlaceholder: "Ex: 1.15",
    btnApply: "Aplicar",
    lblAntControl: "Controle ANT+ FE-C",
    modeSim: "Simulação (%)",
    modeBasic: "Básica",
    lblWeightFec: "Peso (Rolo FE-C)",
    weightAutoTitle: "Sincronizar peso automaticamente com o Zwift",
    weightAuto: "Auto Zwift",
    weightManualTitle: "Fixar peso manualmente (ignora o Zwift)",
    weightManual: "Manual",
    riderWeightTitle: "Peso do ciclista em kg (30 a 250)",
    lblRider: "Ciclista",
    bikeWeightTitle: "Peso da bicicleta em kg (2 a 50)",
    lblBike: "Bike",
    btnSave: "Salvar",
    btnSaved: "Salvo!",
    eyebrowRealtime: "Tempo Real · 60s",
    titleTelemetry: "Telemetria & Resistência",
    metricPower: "Potência",
    metricCadence: "Cadência",
    metricHr: "Cardíaco",
    metricSpeed: "Velocidade",
    chartEmptyHint: "Pedale ou ative o Simulador para ver a curva de potência",
    lblZwiftGrade: "Pista Zwift",
    lblGearOffset: "Ajuste Marcha",
    lblTrainerTarget: "Alvo Rolo",
    eyebrowHardware: "Conexões & Hardware",
    titleDevices: "Dispositivos",
    simSwitchTitle: "Gera dados virtuais para testar sem pedalar",
    lblSimulator: "Simulador",
    btnRescan: "Rebuscar",
    devTrainer: "Smart Trainer FE-C",
    devHrm: "Freq. Cardíaca (ANT+ HRM)",
    devZwift: "Zwift (Wi-Fi / Rede)",
    devBle: "Zwift Play / Click (BLE opcional)",
    rowBleTitle:
      "No Zwift, pareie o Zwift Play diretamente no jogo (Controls) para manter direção, freio e menus. Conectar via BLE aqui ocupa a única conexão Bluetooth do controle e serve apenas para outros apps sem suporte nativo.",
    eyebrowLiveDiag: "Diagnóstico ao Vivo",
    titleLogs: "Logs do Sistema & Eventos",
    filterAll: "Todos",
    filterWarn: "Avisos / Erros",
    filterLogsPlaceholder: "Filtrar logs...",
    btnCopy: "Copiar",
    btnCopied: "Copiado!",
    badgeVsActive: "Marcha Virtual Ativa",
    badgeBothOk: "Zwift + Rolo Conectados",
    badgeTrainerOk: "Rolo OK · Aguardando Zwift",
    badgeAntOk: "ANT+ OK · Pedale p/ acordar rolo",
    badgeWaitingAnt: "Aguardando ANT+ USB",
    recErrBtn: (pts) => `REC ERRO · ${pts} pts`,
    recErrStrip: (err) => `Erro na gravação: ${err} — pare e inicie de novo`,
    recStripActive: (path) => `Gravando: ${path}`,
    recStripLast: (path) => `Último log salvo: ${path}`,
    recStripReady: 'Pronto para gravar treino (atalho <kbd>L</kbd>)',
    gearTitle: (g) => `Marcha ${g} / 24`,
    gearAria: (g) => `Ir para marcha ${g}`,
    peakWatts: (w) => `Pico ${w} W`,
    offsetRelief: "alívio",
    offsetLoad: "carga",
    offsetNeutral: "neutro",
    antNotDetected: "Dongle ANT+ não detectado",
    trainerSimActive: "Simulador Virtual ativo (ID #2026)",
    trainerConnected: (id) => `Smart Trainer FE-C (ID #${id})`,
    trainerWaiting: "Aguardando sinal do Smart Trainer ANT+ FE-C...",
    hrmOff: "Desativado (clique para reativar canal ANT+)",
    hrmEnable: "Ativar",
    hrmDisable: "Desativar",
    hrmSim: (suffix) => `Simulador HRM (ID #2027)${suffix}`,
    hrmConnected: (id, suffix) => `Sensor ANT+ (ID #${id})${suffix}`,
    hrmSearching: "Procurando sensor cardíaco ANT+ (Canal 1)...",
    zwiftConnectedVs: (name) => `Conectado com Marcha Virtual (${name})`,
    zwiftConnected: (name) => `Conectado como ${name}`,
    zwiftPair: (name) => `Pareie "${name}" (Wi-Fi/Rede)`,
    bleBlocksZwift: (name) => `Conectado (${name}) · bloqueia controle no Zwift`,
    bleConnected: (name) => `Conectado: ${name}`,
    bleDisconnect: "Desconectar",
    bleScanning: "Procurando Zwift Play / Click via BLE...",
    bleCancel: "Cancelar",
    bleDisconnecting: "Desconectando e liberando Bluetooth...",
    bleReleasing: "Liberando...",
    bleConfirmWarn: "Aviso: vai tirar o controle do Zwift · clique de novo p/ confirmar",
    bleConfirmBtn: "Confirmar BLE",
    bleHint: "No Zwift, pareie direto no jogo · BLE só p/ outros apps",
    bleConnect: "Conectar",
    logsEmpty: "Nenhum registro encontrado para o filtro atual.",
    gearSourceDefault: "Padrão",
    eyebrowSettings: "Ajustes do Rolo & Ponte",
    titleSettings: "Configurações",
    setTabTrainer: "Rolo",
    setTabZones: "Zonas",
    setTabShifting: "Marchas",
    setTabConnection: "Conexão",
    btnCloseEsc: "Fechar (Esc)",
    secGradeLimits: "Limites de Inclinação do Rolo (FE-C)",
    badgeLive: "Tempo real",
    hintGradeLimits:
      "Limita a inclinação enviada ao rolo conforme a capacidade máxima do seu modelo (não altera a Dificuldade do Rolo no Zwift).",
    lblMinGrade: "Descida mín. (-25 a 0)",
    lblMaxGrade: "Subida máx. (2 a 30)",
    secNetworkAnt: "Rede Direct Connect & IDs ANT+",
    badgeRestart: "Ao reiniciar",
    lblAdvertisedName: "Nome anunciado no Zwift",
    lblAntTrainerId: "ID Rolo ANT+ (0 = auto)",
    lblAntHrmId: "ID HRM ANT+ (0 = auto)",
    useCurrentId: (id) => `Usar #${id}`,
    restartNotice:
      "Alterações de rede ou IDs ANT+ salvas — reinicie o TrainerShift para aplicar.",
    btnResetDefaults: "Restaurar padrões",
    btnCancel: "Cancelar",
    gradeLimitsTooltip: (minG, maxG) =>
      `Limites do rolo: ${minG.toFixed(1)}% a +${maxG.toFixed(1)}% (ajuste em Configurações)`,
    updateBadgeTitle: "Há uma nova versão do TrainerShift disponível",
    updateAvailable: (v) => `Atualização v${v}`,
  },
  en: {
    pageTitle: "TrainerShift — Virtual Shifting",
    brandSubtitle: "ANT+ FE-C · Virtual Shifting",
    brandSubtitleMywhoosh: "ANT+ FE-C · MyWhoosh (OpenBikeControl)",
    platformSwitchTitle: "Switch active platform engine (Zwift or MyWhoosh)",
    eyebrowMywhoosh: "OpenBikeControl · mDNS/TCP",
    titleMywhoosh: "MyWhoosh & Zwift Play",
    mwLblService: "Service",
    mwLblLastAction: "Last input",
    mwLblBattery: "Battery",
    mwLblLiveMonitor: "Zwift Play Live Inputs",
    mwLblShiftMode: "Virtual Shifting",
    mwModeMyshift: "MyShift (MyWhoosh)",
    mwModeLocal: "Local Gears (24v)",
    mwLblDirconFtms: "ANT+ Trainer Bridge",
    mwDirconSwitchTitle:
      "OFF: releases the ANT+ USB dongle so MyWhoosh pairs Trainer + Heart Rate natively (recommended with MyShift). ON: TrainerShift holds the ANT+ USB dongle and exposes the trainer over DirCon FTMS (required for Local Gears 24v).",
    antReleasedMywhoosh: "Released to MyWhoosh (pair Trainer + HRM via ANT+)",
    trainerDirectMywhoosh: "Managed directly by MyWhoosh (ANT+/BLE)",
    hrmDirectMywhoosh: "Pair strap directly in MyWhoosh (ANT+/BLE)",
    mwBadgeConnected: (app) => (app ? `Connected · ${app}` : "OpenBikeControl Connected"),
    mwBadgeWaiting: "Waiting for MyWhoosh...",
    mwGlobalReady: "MyWhoosh + Zwift Play Ready",
    mwGlobalObcOk: "MyWhoosh Connected · Pair Zwift Play",
    mwGlobalBleOk: "Zwift Play OK · Waiting for MyWhoosh",
    mwGlobalWaiting: "MyWhoosh Mode · Waiting for connections",
    lblMywhooshGrade: "MyWhoosh Grade",
    offsetMyshift: "MyShift",
    devMywhoosh: "MyWhoosh (OpenBikeControl)",
    devBleMywhoosh: "Zwift Play / Click (BLE)",
    rowBleTitleMywhoosh:
      "Connect your Zwift Play here via BLE to send shifting, steering, braking, and menu navigation to MyWhoosh over OpenBikeControl.",
    bleHintMywhoosh: "Connect Zwift Play via BLE to control MyWhoosh",
    mywhooshObcConnected: (app, name, ftms) =>
      `${app || "MyWhoosh"} connected (${name})${ftms ? " · FTMS trainer bridge active" : ""}`,
    mywhooshObcWaiting: (name, port, ftms) =>
      `Advertising "${name}" (port ${port || "..."}) · open OpenBikeControl in MyWhoosh${ftms ? " · FTMS trainer bridge active" : ""}`,
    tabCockpitTitle: "Cockpit (Key 1)",
    tabLogsTitle: "Live logs (Key 2)",
    initializing: "Starting...",
    hudShow: "Show HUD", hudHide: "Hide HUD", hudError: "Could not open the HUD.",
    hudBar: "Discrete bar", hudCompact: "Compact", hudAlpha: "Opacity",
    hudGear: "Gear", hudGrade: "Grade",
    hudLayoutLabel: "Layout",
    hudLock: "Lock position and pass clicks through to the game",
    eyebrowSignal: "ANT+ · last 30 s",
    titleSignal: "Signal health",
    btnSignalReset: "Reset",
    sigTrainer: "Trainer (FE-C)",
    sigHrm: "Heart rate (HRM)",
    sigCommands: "Commands to the trainer",
    sigFilters: "Power filters (session)",
    sigLoss: "Packet loss",
    sigRate: "Received rate",
    sigLast: "Last packet",
    sigSearches: "Sync drops",
    sigRestarts: "Dongle restarts",
    sigAcked: "Confirmed / failed",
    sigAck: "Confirmation (median · max)",
    sigShift: "Gear/grade → trainer",
    sigZero: "Isolated 0 W held",
    sigAccum: "Recovered from accumulated power",
    sigFrozen: "Frozen buffer zeroed",
    sigQuality: { good: "Good", fair: "Unstable", poor: "Poor", none: "No data" },
    sigSummary: (q) => `Trainer signal: ${q}`,
    sigSim: "Simulator on · no ANT+ radio",
    sigDemo: "Preview without hardware",
    sigAgo: (s) => `${s < 10 ? s.toFixed(1) : Math.round(s)} s ago`,
    secZones: "Training zones",
    hintZones:
      "Colours power (Zwift's six zones, % of FTP) and heart rate (five zones, % of max HR) on the HUD and the cockpit. Leave 0 to turn them off.",
    lblFtp: "FTP (50 to 600)",
    lblMaxHr: "Max heart rate (100 to 230)",
    useZwiftFtp: (w) => `Use ${w} W from Zwift`,
    secGlobalShift: "Shift with the game in front",
    hintGlobalShift:
      "Shift gears from the keyboard, a remote or a gamepad while Zwift has the focus. The shift keys are kept from the game only when they change gear.",
    gsKeyboard: "Keyboard and remotes",
    gsGamepad: "Gamepad (Xbox / XInput)",
    gsGameOnly: "Only with Zwift or MyWhoosh in front",
    gsUpKey: "Shift up key",
    gsDownKey: "Shift down key",
    gsPadUp: "Gamepad: shift up",
    gsPadDown: "Gamepad: shift down",
    gsPress: "Press a key… (Esc cancels)",
    gsStatus: (kb, pad) =>
      `Keyboard: ${kb ? "active" : "unavailable"} · Gamepad: ${pad ? `connected (${pad})` : "not found"}`,
    recordBtnTitle: "Record workout log to JSONL (Key L)",
    recordWorkout: "Record Ride",
    langBtnTitle: "Switch language (EN / PT)",
    settingsBtnTitle: "Trainer & bridge settings (Key ,)",
    themeBtnTitle: "Toggle light / dark theme",
    eyebrowDrivetrain: "Virtual Drivetrain",
    titleVirtualGear: "Virtual Gear",
    shiftDownTitle: "Shift down (← or [)",
    shiftUpTitle: "Shift up (→ or ])",
    of24: "of 24",
    lblFactor: "Factor",
    lblRatio: "Ratio",
    gearEasy: "1 · Easy",
    keyboardArrows: "Keys: <kbd>←</kbd> <kbd>→</kbd>",
    gearHard: "24 · Hard",
    eyebrowCalibration: "Global Calibration",
    titleGearFactor: "Gear Ratio Factor",
    scaleLighter: "0.25× Easier",
    keysUpDown: "Keys <kbd>↑</kbd> <kbd>↓</kbd>",
    scaleHeavier: "4.00× Harder",
    customFactorPlaceholder: "e.g. 1.15",
    btnApply: "Apply",
    lblAntControl: "ANT+ FE-C Control",
    modeSim: "Simulation (%)",
    modeBasic: "Basic",
    lblWeightFec: "Weight (FE-C Trainer)",
    weightAutoTitle: "Sync weight automatically from Zwift",
    weightAuto: "Auto Zwift",
    weightManualTitle: "Lock manual weight (ignores Zwift)",
    weightManual: "Manual",
    riderWeightTitle: "Rider weight in kg (30 to 250)",
    lblRider: "Rider",
    bikeWeightTitle: "Bike weight in kg (2 to 50)",
    lblBike: "Bike",
    btnSave: "Save",
    btnSaved: "Saved!",
    eyebrowRealtime: "Real Time · 60s",
    titleTelemetry: "Telemetry & Resistance",
    metricPower: "Power",
    metricCadence: "Cadence",
    metricHr: "Heart Rate",
    metricSpeed: "Speed",
    chartEmptyHint: "Pedal or enable Simulator to view the power curve",
    lblZwiftGrade: "Zwift Grade",
    lblGearOffset: "Gear Offset",
    lblTrainerTarget: "Trainer Target",
    eyebrowHardware: "Connections & Hardware",
    titleDevices: "Devices",
    simSwitchTitle: "Generate virtual telemetry to test without pedaling",
    lblSimulator: "Simulator",
    btnRescan: "Rescan",
    devTrainer: "Smart Trainer FE-C",
    devHrm: "Heart Rate (ANT+ HRM)",
    devZwift: "Zwift (Wi-Fi / Network)",
    devBle: "Zwift Play / Click (optional BLE)",
    rowBleTitle:
      "In Zwift, pair Zwift Play directly in the game (Controls) to keep steering, braking, and menus. Connecting via BLE here holds the controller's only Bluetooth link and is meant for other apps without native support.",
    eyebrowLiveDiag: "Live Diagnostics",
    titleLogs: "System Logs & Events",
    filterAll: "All",
    filterWarn: "Warnings / Errors",
    filterLogsPlaceholder: "Filter logs...",
    btnCopy: "Copy",
    btnCopied: "Copied!",
    badgeVsActive: "Virtual Shifting Active",
    badgeBothOk: "Zwift + Trainer Connected",
    badgeTrainerOk: "Trainer OK · Waiting for Zwift",
    badgeAntOk: "ANT+ OK · Pedal to wake trainer",
    badgeWaitingAnt: "Waiting for ANT+ USB",
    recErrBtn: (pts) => `REC ERR · ${pts} pts`,
    recErrStrip: (err) => `Recording error: ${err} — stop and start again`,
    recStripActive: (path) => `Recording: ${path}`,
    recStripLast: (path) => `Last saved log: ${path}`,
    recStripReady: 'Ready to record workout (shortcut <kbd>L</kbd>)',
    gearTitle: (g) => `Gear ${g} / 24`,
    gearAria: (g) => `Set gear ${g}`,
    peakWatts: (w) => `Peak ${w} W`,
    offsetRelief: "easier",
    offsetLoad: "harder",
    offsetNeutral: "neutral",
    antNotDetected: "ANT+ dongle not detected",
    trainerSimActive: "Virtual Simulator active (ID #2026)",
    trainerConnected: (id) => `Smart Trainer FE-C (ID #${id})`,
    trainerWaiting: "Waiting for ANT+ FE-C Smart Trainer...",
    hrmOff: "Disabled (click to re-enable ANT+ channel)",
    hrmEnable: "Enable",
    hrmDisable: "Disable",
    hrmSim: (suffix) => `HRM Simulator (ID #2027)${suffix}`,
    hrmConnected: (id, suffix) => `ANT+ Sensor (ID #${id})${suffix}`,
    hrmSearching: "Searching for ANT+ Heart Rate sensor (Ch 1)...",
    zwiftConnectedVs: (name) => `Connected with Virtual Shifting (${name})`,
    zwiftConnected: (name) => `Connected as ${name}`,
    zwiftPair: (name) => `Pair "${name}" (Wi-Fi/Network)`,
    bleBlocksZwift: (name) => `Connected (${name}) · blocks controller in Zwift`,
    bleConnected: (name) => `Connected: ${name}`,
    bleDisconnect: "Disconnect",
    bleScanning: "Scanning for Zwift Play / Click via BLE...",
    bleCancel: "Cancel",
    bleDisconnecting: "Disconnecting and releasing Bluetooth...",
    bleReleasing: "Releasing...",
    bleConfirmWarn: "Warning: takes controller away from Zwift · click again to confirm",
    bleConfirmBtn: "Confirm BLE",
    bleHint: "In Zwift, pair in-game · BLE only for other apps",
    bleConnect: "Connect",
    logsEmpty: "No log entries match the current filter.",
    gearSourceDefault: "Default",
    eyebrowSettings: "Trainer & Bridge Settings",
    titleSettings: "Settings",
    setTabTrainer: "Trainer",
    setTabZones: "Zones",
    setTabShifting: "Shifting",
    setTabConnection: "Connection",
    btnCloseEsc: "Close (Esc)",
    secGradeLimits: "Trainer Grade Limits (FE-C)",
    badgeLive: "Live",
    hintGradeLimits:
      "Caps the grade sent to your trainer to match its maximum simulated incline (separate from Zwift Trainer Difficulty).",
    lblMinGrade: "Min grade (-25 to 0)",
    lblMaxGrade: "Max grade (2 to 30)",
    secNetworkAnt: "Direct Connect & ANT+ IDs",
    badgeRestart: "On restart",
    lblAdvertisedName: "Direct Connect trainer name",
    lblAntTrainerId: "ANT+ Trainer ID (0 = auto)",
    lblAntHrmId: "ANT+ HRM ID (0 = auto)",
    useCurrentId: (id) => `Use #${id}`,
    restartNotice:
      "Network or ANT+ ID changes saved — restart TrainerShift to apply.",
    btnResetDefaults: "Reset defaults",
    btnCancel: "Cancel",
    gradeLimitsTooltip: (minG, maxG) =>
      `Trainer limits: ${minG.toFixed(1)}% to +${maxG.toFixed(1)}% (adjust in Settings)`,
    updateBadgeTitle: "A newer version of TrainerShift is available",
    updateAvailable: (v) => `Update v${v}`,
  },
};

let currentLang = "en";
let latestState = null;
let systemLogs = [];
let activeTab = "cockpit";
let logFilter = "all";
let logQuery = "";
let weightDirty = false;
let settingsOpen = false;
let settingsSaveTimer = null;
let bleConfirmArmed = false;
let bleConfirmTimer = null;

function t(key, ...args) {
  const dict = I18N[currentLang] || I18N.en;
  const val = dict[key];
  return typeof val === "function" ? val(...args) : val;
}

function initLang() {
  const saved = localStorage.getItem("zwiftant-lang");
  if (saved === "pt" || saved === "en") {
    applyLang(saved);
  } else {
    applyLang("en");
  }
}

function applyLang(lang) {
  currentLang = lang === "pt" ? "pt" : "en";
  localStorage.setItem("zwiftant-lang", currentLang);
  document.documentElement.lang = currentLang === "pt" ? "pt-BR" : "en";
  document.title = t("pageTitle");

  const langBtn = el("btnLang");
  if (langBtn) {
    langBtn.textContent = currentLang.toUpperCase();
  }

  document.querySelectorAll("[data-i18n]").forEach((node) => {
    const val = t(node.dataset.i18n);
    if (val !== undefined) node.textContent = val;
  });
  document.querySelectorAll("[data-i18n-html]").forEach((node) => {
    const val = t(node.dataset.i18nHtml);
    if (val !== undefined) node.innerHTML = val;
  });
  document.querySelectorAll("[data-i18n-title]").forEach((node) => {
    const val = t(node.dataset.i18nTitle);
    if (val !== undefined) node.title = val;
  });
  document.querySelectorAll("[data-i18n-placeholder]").forEach((node) => {
    const val = t(node.dataset.i18nPlaceholder);
    if (val !== undefined) node.placeholder = val;
  });

  document.querySelectorAll(".cassette-stop").forEach((btn) => {
    const g = Number(btn.dataset.gear);
    btn.title = t("gearTitle", g);
    btn.setAttribute("aria-label", t("gearAria", g));
  });

  if (latestState) {
    render(latestState);
  }
  renderUpdateBadge();
  renderLogs();
}

function disarmBleConfirm() {
  bleConfirmArmed = false;
  if (bleConfirmTimer) {
    clearTimeout(bleConfirmTimer);
    bleConfirmTimer = null;
  }
}

const GEAR_RING_CIRCUMFERENCE = 2 * Math.PI * 74; // ~464.956

// --------------------------------------------------------------------------
// Inicialização de controles dinâmicos
// --------------------------------------------------------------------------

function buildCassette() {
  const bar = el("cassetteBar");
  bar.innerHTML = "";
  for (let g = 1; g <= 24; g++) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "cassette-stop";
    btn.dataset.gear = String(g);
    btn.title = t("gearTitle", g);
    btn.setAttribute("aria-label", t("gearAria", g));
    btn.addEventListener("click", () => post("/api/gear", { gear: g }));
    bar.appendChild(btn);
  }
}

function initTheme() {
  const saved = localStorage.getItem("zwiftant-theme") || "light";
  applyTheme(saved);
}

function applyTheme(theme) {
  document.documentElement.setAttribute("data-theme", theme);
  localStorage.setItem("zwiftant-theme", theme);
  el("iconMoon").classList.toggle("hidden", theme === "dark");
  el("iconSun").classList.toggle("hidden", theme !== "dark");
}

function setActiveTab(tab) {
  activeTab = tab;
  el("tabCockpit").classList.toggle("active", tab === "cockpit");
  el("tabLogs").classList.toggle("active", tab === "logs");
  el("viewCockpit").classList.toggle("hidden", tab !== "cockpit");
  el("viewLogs").classList.toggle("hidden", tab !== "logs");
  if (tab === "logs") {
    fetchLogs();
  }
}

// --------------------------------------------------------------------------
// Comunicação API, WebSocket & Checagem de Versão
// --------------------------------------------------------------------------

const VERSION_CHECK_URL = "https://andrelima-arch.github.io/trainershift/version.json";
const ALLOWED_RELEASE_URL_PREFIX = "https://github.com/andrelima-arch/trainershift/";

function getDemoBackend() {
  return typeof window !== "undefined" && window.TRAINERSHIFT_DEMO_BACKEND ? window.TRAINERSHIFT_DEMO_BACKEND : null;
}

let activeSocket = null;
let reconnectTimer = null;
let updateCheckStarted = false;
let availableUpdate = null;

function buildWsUrl() {
  const proto = location.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${location.host}/ws`;
}

function parseSemver(raw) {
  const m = String(raw || "")
    .trim()
    .match(/^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?$/);
  if (!m) return null;
  return {
    major: Number(m[1]),
    minor: Number(m[2]),
    patch: Number(m[3]),
    pre: m[4] || "",
  };
}

function isNewerSemver(remoteRaw, currentRaw) {
  const remote = parseSemver(remoteRaw);
  const current = parseSemver(currentRaw);
  if (!remote || !current) return false;
  if (remote.major !== current.major) return remote.major > current.major;
  if (remote.minor !== current.minor) return remote.minor > current.minor;
  if (remote.patch !== current.patch) return remote.patch > current.patch;
  return Boolean(current.pre) && !remote.pre;
}

function renderUpdateBadge() {
  const badge = el("updateBadge");
  const txt = el("updateBadgeText");
  if (!badge || !txt) return;
  if (!availableUpdate) {
    badge.classList.add("hidden");
    return;
  }
  txt.textContent = t("updateAvailable", availableUpdate.version);
  badge.href = availableUpdate.url;
  badge.classList.remove("hidden");
}

async function maybeCheckForUpdates(currentVersion) {
  if (getDemoBackend() || updateCheckStarted || !currentVersion) return;
  updateCheckStarted = true;

  const controller = typeof AbortController !== "undefined" ? new AbortController() : null;
  const timer = controller ? setTimeout(() => controller.abort(), 3500) : null;

  try {
    const res = await fetch(VERSION_CHECK_URL, {
      cache: "no-store",
      signal: controller ? controller.signal : undefined,
    });
    if (!res.ok) return;
    const data = await res.json();
    const remoteVer = String(data?.version || data?.tag || "").replace(/^v/i, "");
    if (!isNewerSemver(remoteVer, currentVersion)) return;

    const rawUrl = typeof data?.release_url === "string" ? data.release_url : "";
    const safeUrl = rawUrl.startsWith(ALLOWED_RELEASE_URL_PREFIX)
      ? rawUrl
      : `${ALLOWED_RELEASE_URL_PREFIX}releases/latest`;

    availableUpdate = { version: remoteVer, url: safeUrl };
    renderUpdateBadge();
  } catch (_) {
    // Falha silenciosa offline ou por timeout — nunca bloqueia nem exibe erro
  } finally {
    if (timer) clearTimeout(timer);
  }
}

async function post(url, body = {}) {
  const demo = getDemoBackend();
  if (demo) {
    const snap = demo.post(url, body);
    if (snap) render(snap);
    return snap;
  }
  try {
    const res = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    if (res.ok) {
      const snap = await res.json();
      render(snap);
      return snap;
    }
  } catch (err) {
    console.error("Erro na requisição:", err);
  }
  return null;
}

async function fetchState() {
  const demo = getDemoBackend();
  if (demo) {
    const snap = demo.getState();
    if (snap) render(snap);
    return;
  }
  try {
    const res = await fetch("/api/state", { cache: "no-store" });
    if (res.ok) {
      render(await res.json());
    }
  } catch (err) {
    console.error("Erro ao buscar estado inicial:", err);
  }
}

async function fetchLogs() {
  const demo = getDemoBackend();
  if (demo) {
    const lines = demo.getLogs();
    if (Array.isArray(lines)) {
      systemLogs = lines;
      renderLogs();
    }
    return;
  }
  try {
    const res = await fetch("/api/logs", { cache: "no-store" });
    if (res.ok) {
      const data = await res.json();
      if (Array.isArray(data.lines) && data.lines.length > 0) {
        systemLogs = data.lines;
      } else if (latestState && Array.isArray(latestState.logs)) {
        systemLogs = latestState.logs;
      }
      renderLogs();
    }
  } catch (_) {}
}

function connectWebSocket() {
  const demo = getDemoBackend();
  if (demo) {
    demo.subscribe((snap) => render(snap));
    return;
  }

  if (reconnectTimer) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }

  if (activeSocket) {
    const prev = activeSocket;
    activeSocket = null;
    prev.onopen = null;
    prev.onmessage = null;
    prev.onclose = null;
    prev.onerror = null;
    try {
      prev.close();
    } catch (_) {}
  }

  let ws;
  try {
    ws = new WebSocket(buildWsUrl());
  } catch (_) {
    scheduleReconnect();
    return;
  }

  activeSocket = ws;

  ws.onmessage = (ev) => {
    try {
      render(JSON.parse(ev.data));
    } catch (err) {
      console.error("Erro ao processar WebSocket:", err);
    }
  };

  ws.onclose = () => {
    if (activeSocket !== ws) return;
    activeSocket = null;
    scheduleReconnect();
  };

  ws.onerror = () => {
    // onclose fará o agendamento de reconexão
  };
}

function scheduleReconnect() {
  if (reconnectTimer) return;
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    connectWebSocket();
  }, 1000);
}

// --------------------------------------------------------------------------
// Helpers visuais (curva suave SVG, slider, tempo)
// --------------------------------------------------------------------------

function formatDuration(sec) {
  const s = Math.max(0, Math.floor(sec || 0));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

function formatSigned(val, digits = 1) {
  const n = Number(val || 0);
  return `${n >= 0 ? "+" : ""}${n.toFixed(digits)}%`;
}

function setDot(id, status) {
  el(id).className = `status-dot ${status}`;
}

function updateSliderVisual(val) {
  const min = 0.25;
  const max = 4.0;
  const clamped = Math.min(max, Math.max(min, val));
  const pct = ((clamped - min) / (max - min)) * 100;
  el("factorFill").style.width = `${pct.toFixed(2)}%`;
  el("sliderPct").textContent = `${clamped.toFixed(2)}×`;
}

function renderPowerWave(history) {
  const areaPath = el("waveAreaPath");
  const linePath = el("waveLinePath");
  const tipMarker = el("waveTipMarker");
  const hint = el("chartEmptyHint");

  const values = Array.isArray(history) && history.length > 1 ? history : new Array(60).fill(0);
  const peak = Math.max(...values, 0);
  el("powerPeakBadge").textContent = t("peakWatts", peak);
  hint.classList.toggle("hidden-hint", peak > 0);

  const W = 460;
  const H = 100;
  const padX = 8;
  const padTop = 12;
  const baseY = 88;
  const maxScale = Math.max(peak * 1.15, 100);
  const stepX = (W - padX * 2) / (values.length - 1);

  const pts = values.map((v, i) => ({
    x: padX + i * stepX,
    y: baseY - (Math.max(0, v) / maxScale) * (baseY - padTop),
  }));

  // Curva cúbica suave (Catmull-Rom → Bezier)
  let d = `M ${pts[0].x.toFixed(1)} ${pts[0].y.toFixed(1)}`;
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[Math.max(0, i - 1)];
    const p1 = pts[i];
    const p2 = pts[i + 1];
    const p3 = pts[Math.min(pts.length - 1, i + 2)];

    const cp1x = p1.x + (p2.x - p0.x) / 6;
    const cp1y = Math.min(baseY, Math.max(padTop - 4, p1.y + (p2.y - p0.y) / 6));
    const cp2x = p2.x - (p3.x - p1.x) / 6;
    const cp2y = Math.min(baseY, Math.max(padTop - 4, p2.y - (p3.y - p1.y) / 6));

    d += ` C ${cp1x.toFixed(1)} ${cp1y.toFixed(1)}, ${cp2x.toFixed(1)} ${cp2y.toFixed(1)}, ${p2.x.toFixed(1)} ${p2.y.toFixed(1)}`;
  }

  const last = pts[pts.length - 1];
  const area = `${d} L ${last.x.toFixed(1)} ${H} L ${pts[0].x.toFixed(1)} ${H} Z`;

  linePath.setAttribute("d", d);
  areaPath.setAttribute("d", area);

  // Posiciona marcador circular perfeitamente proporcional fora da distorção SVG
  const leftPct = (last.x / W) * 100;
  const topPct = (last.y / H) * 100;
  tipMarker.style.left = `calc(8px + (100% - 16px) * ${(leftPct / 100).toFixed(4)})`;
  tipMarker.style.top = `calc(8px + (100% - 12px) * ${(topPct / 100).toFixed(4)})`;
}

// --------------------------------------------------------------------------
// Renderização principal do estado
// --------------------------------------------------------------------------

function render(state) {
  latestState = state;
  window.trainerShiftState = state;
  if (state?.app_version) {
    maybeCheckForUpdates(state.app_version);
  }
  const { config, devices, telemetry, recording, logs } = state;
  const mywhoosh = state.mywhoosh || {};
  const isMywhoosh = config.platform_mode === "mywhoosh";
  const isMyshift = isMywhoosh && (config.mywhoosh_shift_mode || "myshift") === "myshift";

  // Seletor de plataforma & subtítulo
  document.querySelectorAll("#platformSwitchGroup .platform-pill").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.platform === (isMywhoosh ? "mywhoosh" : "zwift"));
  });
  const brandSub = el("brandSubtitle");
  if (brandSub) {
    brandSub.textContent = isMywhoosh ? t("brandSubtitleMywhoosh") : t("brandSubtitle");
  }

  // Visibilidade dos cards (Zwift: intocado; MyWhoosh + MyShift: substitui cardGear; MyWhoosh + LocalGears: ambos)
  const cardMywhoosh = el("cardMywhoosh");
  const cardGear = el("cardGear");
  if (cardMywhoosh) {
    cardMywhoosh.classList.toggle("hidden", !isMywhoosh);
    cardMywhoosh.classList.toggle("is-wide", isMywhoosh && !isMyshift);
  }
  if (cardGear) {
    cardGear.classList.toggle("hidden", isMyshift);
  }

  // Conteúdo do card MyWhoosh / OpenBikeControl
  if (isMywhoosh) {
    const obcBadge = el("mwObcBadge");
    if (obcBadge) {
      obcBadge.textContent = mywhoosh.obc_connected
        ? t("mwBadgeConnected", mywhoosh.obc_app_name)
        : t("mwBadgeWaiting");
    }
    const svcInfo = el("mwServiceInfo");
    if (svcInfo) {
      const obcName = mywhoosh.obc_advertised_name || config.mywhoosh_obc_name || "TrainerShift Play";
      svcInfo.textContent = mywhoosh.obc_port ? `${obcName} :${mywhoosh.obc_port}` : obcName;
    }
    const lastAction = el("mwLastAction");
    if (lastAction) {
      lastAction.textContent = mywhoosh.obc_last_action || "--";
    }
    const batEl = el("mwBattery");
    if (batEl) {
      batEl.textContent =
        typeof mywhoosh.controller_battery_pct === "number"
          ? `${mywhoosh.controller_battery_pct}%`
          : "--";
    }

    const ctrl = mywhoosh.controller_state || {};
    const setChip = (id, active) => {
      const node = el(id);
      if (node) node.classList.toggle("active", Boolean(active));
    };
    setChip("mwBtnShiftDown", ctrl.shift_up_left || ctrl.shift_down_left);
    setChip("mwBtnShiftUp", ctrl.shift_up_right || ctrl.shift_down_right);
    setChip("mwBtnSteerLeft", Number(ctrl.analog_left || 0) >= 25);
    setChip("mwBtnSteerRight", Number(ctrl.analog_right || 0) >= 25);
    setChip(
      "mwBtnBrake",
      Number(ctrl.analog_left || 0) <= -25 || Number(ctrl.analog_right || 0) <= -25
    );
    setChip("mwBtnDpadUp", ctrl.dpad_up);
    setChip("mwBtnDpadDown", ctrl.dpad_down);
    setChip("mwBtnDpadLeft", ctrl.dpad_left);
    setChip("mwBtnDpadRight", ctrl.dpad_right);
    setChip("mwBtnA", ctrl.button_a);
    setChip("mwBtnB", ctrl.button_b);
    setChip("mwBtnY", ctrl.button_y);
    setChip("mwBtnZ", ctrl.button_z);

    document.querySelectorAll("#mywhooshShiftGroup .seg-pill").forEach((btn) => {
      btn.classList.toggle(
        "active",
        btn.dataset.shiftMode === (config.mywhoosh_shift_mode || "myshift")
      );
    });
    const chkMwDircon = el("chkMywhooshDircon");
    if (chkMwDircon) {
      chkMwDircon.checked = config.mywhoosh_dircon_enabled !== false;
    }
  }

  // Badge global no topo
  const badge = el("globalBadge");
  const badgeTxt = el("globalBadgeText");
  if (isMywhoosh) {
    const bleOk = devices.ble_controller_state === "connected";
    if (mywhoosh.obc_connected && bleOk) {
      badgeTxt.textContent = t("mwGlobalReady");
      badge.className = "status-pill status-ok";
    } else if (mywhoosh.obc_connected) {
      badgeTxt.textContent = t("mwGlobalObcOk");
      badge.className = "status-pill status-warn";
    } else if (bleOk) {
      badgeTxt.textContent = t("mwGlobalBleOk");
      badge.className = "status-pill status-warn";
    } else {
      badgeTxt.textContent = t("mwGlobalWaiting");
      badge.className = "status-pill status-muted";
    }
  } else if (devices.zwift_connected && devices.zwift_virtual_shifting_active && devices.trainer_connected) {
    badgeTxt.textContent = t("badgeVsActive");
    badge.className = "status-pill status-ok";
  } else if (devices.zwift_connected && devices.trainer_connected) {
    badgeTxt.textContent = t("badgeBothOk");
    badge.className = "status-pill status-ok";
  } else if (devices.trainer_connected) {
    badgeTxt.textContent = t("badgeTrainerOk");
    badge.className = "status-pill status-warn";
  } else if (devices.ant_stick_detected) {
    badgeTxt.textContent = t("badgeAntOk");
    badge.className = "status-pill status-warn";
  } else {
    badgeTxt.textContent = t("badgeWaitingAnt");
    badge.className = "status-pill status-muted";
  }

  // Botão de gravação + rodapé
  const recBtn = el("btnRecord");
  const recTxt = el("btnRecordText");
  const recStripDot = el("recStripDot");
  const recStripTxt = el("txtRecordingStatus");

  if (recording && recording.active) {
    if (recording.error) {
      recBtn.classList.remove("recording");
      recBtn.classList.add("recording-error");
      recTxt.textContent = t("recErrBtn", recording.samples);
      recStripDot.classList.remove("active");
      recStripDot.classList.add("error");
      const errMsg = t("recErrStrip", recording.error);
      recStripTxt.textContent = errMsg;
      recStripTxt.title = errMsg;
    } else {
      recBtn.classList.add("recording");
      recBtn.classList.remove("recording-error");
      recTxt.textContent = `REC ${formatDuration(recording.elapsed_sec)} · ${recording.samples} pts`;
      recStripDot.classList.add("active");
      recStripDot.classList.remove("error");
      const recMsg = t("recStripActive", recording.file_path || "logs/treino.jsonl");
      recStripTxt.textContent = recMsg;
      recStripTxt.title = recMsg;
    }
  } else {
    recBtn.classList.remove("recording", "recording-error");
    recTxt.textContent = t("recordWorkout");
    recStripDot.classList.remove("active", "error");
    recStripTxt.removeAttribute("title");
    if (recording && recording.last_saved_file) {
      recStripTxt.textContent = t("recStripLast", recording.last_saved_file);
    } else {
      recStripTxt.innerHTML = t("recStripReady");
    }
  }

  // Marcha Virtual + Gauge Radial
  const gear = Math.min(24, Math.max(1, telemetry.virtual_gear || 11));
  el("virtualGear").textContent = gear;
  el("zwiftRatio").textContent = telemetry.zwift_gear_ratio.toFixed(2);
  el("factorInline").textContent = config.gear_factor.toFixed(2);
  el("effectiveRatio").textContent = telemetry.effective_gear_ratio.toFixed(2);
  const rawGearSource = telemetry.gear_source || "Default";
  const gearSourceLower = rawGearSource.toLowerCase();
  el("gearSourceBadge").textContent =
    gearSourceLower === "default" || gearSourceLower === "padrão"
      ? t("gearSourceDefault")
      : rawGearSource;

  const arc = el("gearArc");
  const gearProgress = gear / 24;
  arc.style.strokeDasharray = `${GEAR_RING_CIRCUMFERENCE.toFixed(1)}`;
  arc.style.strokeDashoffset = `${(GEAR_RING_CIRCUMFERENCE * (1 - gearProgress)).toFixed(1)}`;

  const fillPct = ((gear - 1) / 23) * 100;
  el("cassetteFill").style.width = `${fillPct.toFixed(2)}%`;

  document.querySelectorAll(".cassette-stop").forEach((node) => {
    node.classList.toggle("active", Number(node.dataset.gear) === gear);
  });

  // Fator de Gear Ratio
  el("factorBadge").textContent = `${config.gear_factor.toFixed(2)}×`;
  const slider = el("factorSlider");
  if (document.activeElement !== slider) {
    slider.value = config.gear_factor.toFixed(2);
    updateSliderVisual(config.gear_factor);
  }

  document.querySelectorAll(".preset-tile").forEach((btn) => {
    const val = Number(btn.dataset.factor);
    btn.classList.toggle("active", Math.abs(val - config.gear_factor) < 0.015);
  });

  // Modo ANT+
  document.querySelectorAll("#controlModeGroup .seg-pill").forEach((btn) => {
    btn.classList.toggle("active", btn.dataset.mode === config.control_mode);
  });

  // Peso configurável (Auto Zwift vs Manual)
  const isManualWeight = Boolean(config.use_custom_weight);
  const activeRiderKg = Number(telemetry.rider_weight_kg ?? config.rider_weight_kg ?? 75.0);
  const activeBikeKg = Number(telemetry.bike_weight_kg ?? config.bike_weight_kg ?? 9.0);
  const weightSrc = telemetry.weight_source || (isManualWeight ? "Manual" : "Auto");
  const totalKg = activeRiderKg + activeBikeKg;
  const weightBadge = el("weightSourceBadge");
  if (weightBadge) {
    weightBadge.textContent = `${weightSrc} · ${totalKg.toFixed(1)} kg`;
  }
  document.querySelectorAll("#weightModeGroup .seg-pill").forEach((btn) => {
    const mode = btn.dataset.weightMode;
    btn.classList.toggle("active", isManualWeight ? mode === "manual" : mode === "auto");
  });
  const weightForm = el("weightForm");
  const riderInput = el("riderWeightInput");
  const bikeInput = el("bikeWeightInput");
  const btnWeightSave = el("btnWeightSave");
  if (weightForm) weightForm.classList.toggle("is-auto", !isManualWeight);
  if (riderInput) riderInput.disabled = !isManualWeight;
  if (bikeInput) bikeInput.disabled = !isManualWeight;
  if (btnWeightSave) btnWeightSave.classList.toggle("hidden", !isManualWeight);
  if (!isManualWeight) {
    weightDirty = false;
  }
  const editingWeight =
    isManualWeight && (weightDirty || (weightForm && weightForm.contains(document.activeElement)));
  if (!editingWeight) {
    if (riderInput) riderInput.value = activeRiderKg.toFixed(1);
    if (bikeInput) bikeInput.value = activeBikeKg.toFixed(1);
  }

  // Telemetria & Onda de Potência
  paintZones(state);
  el("valPower").textContent = telemetry.power_watts;
  el("valCadence").textContent = telemetry.cadence_rpm;
  const hrVal = Number(telemetry.heart_rate_bpm || 0);
  el("valHeartRate").textContent = hrVal > 0 ? String(hrVal) : "--";
  el("valSpeed").textContent = telemetry.speed_kmh.toFixed(1);
  renderPowerWave(telemetry.power_history);

  const lblGrade = el("lblGradeSource");
  if (lblGrade) {
    lblGrade.textContent = isMywhoosh ? t("lblMywhooshGrade") : t("lblZwiftGrade");
  }
  el("valZwiftGrade").textContent = formatSigned(telemetry.zwift_grade_pct, 1);
  const offset = Number(telemetry.gear_grade_offset_pct || 0);
  const offsetTag = isMyshift
    ? t("offsetMyshift")
    : offset < -0.05
      ? t("offsetRelief")
      : offset > 0.05
        ? t("offsetLoad")
        : t("offsetNeutral");
  el("valGearOffset").textContent = `${formatSigned(offset, 1)} (${offsetTag})`;

  if (config.control_mode === "basic_resistance") {
    el("valTrainerGrade").textContent = `${telemetry.trainer_basic_resistance_pct.toFixed(0)}% res`;
  } else {
    el("valTrainerGrade").textContent = formatSigned(telemetry.trainer_grade_pct, 1);
  }
  const gradeTargetBox = el("gradeTargetBox");
  if (gradeTargetBox) {
    const minG = Number(config.min_grade_pct ?? -10.0);
    const maxG = Number(config.max_grade_pct ?? 16.0);
    gradeTargetBox.title = t("gradeLimitsTooltip", minG, maxG);
  }

  // Indicador de reinício pendente nas Configurações
  const restartReq = Boolean(state.restart_required);
  const pendingDot = el("settingsPendingDot");
  if (pendingDot) {
    pendingDot.classList.toggle("hidden", !restartReq);
  }
  const restartBanner = el("settingsRestartBanner");
  if (restartBanner) {
    restartBanner.classList.toggle("hidden", !restartReq);
  }
  if (settingsOpen) {
    syncSettingsQuickIds(state);
  }

  // Simulador toggle
  el("chkSimulator").checked = config.simulator_mode;

  // Dispositivos
  const antReleasedToMywhoosh =
    isMywhoosh && !Boolean(mywhoosh.dircon_ftms_active) && !config.simulator_mode;

  if (antReleasedToMywhoosh) {
    setDot("dotAntStick", "");
    el("txtAntStick").textContent = t("antReleasedMywhoosh");
  } else if (devices.ant_stick_detected) {
    setDot("dotAntStick", "ok");
    el("txtAntStick").textContent = devices.ant_stick_name;
  } else {
    setDot("dotAntStick", "err");
    el("txtAntStick").textContent = devices.ant_stick_error || t("antNotDetected");
  }

  if (antReleasedToMywhoosh) {
    setDot("dotTrainer", "");
    el("txtTrainer").textContent = t("trainerDirectMywhoosh");
  } else if (devices.trainer_connected) {
    setDot("dotTrainer", "ok");
    el("txtTrainer").textContent = config.simulator_mode
      ? t("trainerSimActive")
      : t("trainerConnected", devices.trainer_device_id || "auto");
  } else {
    setDot("dotTrainer", devices.ant_stick_detected ? "warn" : "");
    el("txtTrainer").textContent = t("trainerWaiting");
  }

  const hrmBtn = el("btnHrmToggle");
  if (antReleasedToMywhoosh) {
    setDot("dotHrm", "");
    el("txtHrm").textContent = t("hrmDirectMywhoosh");
    if (hrmBtn) hrmBtn.textContent = config.hrm_enabled ? t("hrmDisable") : t("hrmEnable");
  } else if (!config.hrm_enabled) {
    setDot("dotHrm", "");
    el("txtHrm").textContent = t("hrmOff");
    if (hrmBtn) hrmBtn.textContent = t("hrmEnable");
  } else if (devices.hrm_connected) {
    setDot("dotHrm", "ok");
    const hrSuffix = hrVal > 0 ? ` · ${hrVal} bpm` : "";
    el("txtHrm").textContent = config.simulator_mode
      ? t("hrmSim", hrSuffix)
      : t("hrmConnected", devices.hrm_device_id || "auto", hrSuffix);
    if (hrmBtn) hrmBtn.textContent = t("hrmDisable");
  } else {
    setDot("dotHrm", devices.ant_stick_detected ? "warn" : "");
    el("txtHrm").textContent = t("hrmSearching");
    if (hrmBtn) hrmBtn.textContent = t("hrmDisable");
  }

  const devNetName = el("devNetworkName");
  if (isMywhoosh) {
    if (devNetName) devNetName.textContent = t("devMywhoosh");
    const obcName = mywhoosh.obc_advertised_name || config.mywhoosh_obc_name || "TrainerShift Play";
    const ftmsActive = Boolean(mywhoosh.dircon_ftms_active);
    if (mywhoosh.obc_connected) {
      setDot("dotZwift", "ok");
      el("txtZwift").textContent = t(
        "mywhooshObcConnected",
        mywhoosh.obc_app_name,
        obcName,
        ftmsActive
      );
    } else {
      setDot("dotZwift", "warn");
      el("txtZwift").textContent = t(
        "mywhooshObcWaiting",
        obcName,
        mywhoosh.obc_port,
        ftmsActive
      );
    }
  } else {
    if (devNetName) devNetName.textContent = t("devZwift");
    if (devices.zwift_connected) {
      setDot("dotZwift", "ok");
      el("txtZwift").textContent = devices.zwift_virtual_shifting_active
        ? t("zwiftConnectedVs", devices.zwift_advertised_name)
        : t("zwiftConnected", devices.zwift_advertised_name);
    } else {
      setDot("dotZwift", "warn");
      el("txtZwift").textContent = t("zwiftPair", devices.zwift_advertised_name);
    }
  }

  const devBleName = el("devBleName");
  const rowBle = el("rowBle");
  if (devBleName) {
    devBleName.textContent = isMywhoosh ? t("devBleMywhoosh") : t("devBle");
  }
  if (rowBle) {
    rowBle.title = isMywhoosh ? t("rowBleTitleMywhoosh") : t("rowBleTitle");
  }

  const bleBtn = el("btnBleToggle");
  const txtBle = el("txtBle");
  const bleState = devices.ble_controller_state || "idle";
  if (bleState !== "idle" || isMywhoosh || !devices.zwift_connected) {
    disarmBleConfirm();
  }

  txtBle.classList.remove("text-warn");
  bleBtn.classList.remove("btn-warn");
  bleBtn.disabled = false;

  if (bleState === "connected") {
    const devName = devices.ble_controller_name || "Zwift Controller";
    if (!isMywhoosh && devices.zwift_connected) {
      setDot("dotBle", "warn");
      txtBle.textContent = t("bleBlocksZwift", devName);
      txtBle.classList.add("text-warn");
      bleBtn.classList.add("btn-warn");
    } else {
      setDot("dotBle", "ok");
      txtBle.textContent = t("bleConnected", devName);
    }
    bleBtn.textContent = t("bleDisconnect");
  } else if (bleState === "scanning") {
    setDot("dotBle", "warn");
    txtBle.textContent = t("bleScanning");
    bleBtn.textContent = t("bleCancel");
  } else if (bleState === "disconnecting") {
    setDot("dotBle", "warn");
    txtBle.textContent = t("bleDisconnecting");
    bleBtn.textContent = t("bleReleasing");
    bleBtn.disabled = true;
  } else if (bleConfirmArmed) {
    setDot("dotBle", "warn");
    txtBle.textContent = t("bleConfirmWarn");
    txtBle.classList.add("text-warn");
    bleBtn.textContent = t("bleConfirmBtn");
    bleBtn.classList.add("btn-warn");
  } else {
    setDot("dotBle", devices.ble_controller_error ? "err" : "");
    txtBle.textContent =
      devices.ble_controller_error || (isMywhoosh ? t("bleHintMywhoosh") : t("bleHint"));
    bleBtn.textContent = t("bleConnect");
  }
  txtBle.title = txtBle.textContent;

  // Fallback de contagem caso logs do sistema ainda não tenham carregado
  if (systemLogs.length === 0 && Array.isArray(logs)) {
    systemLogs = logs;
    renderLogs();
  }
}

function renderLogs() {
  const count = systemLogs.length;
  el("logCountBadge").textContent = count > 99 ? "99+" : String(count);

  if (activeTab !== "logs") return;

  const stream = el("logStream");
  const query = logQuery.trim().toLowerCase();
  const filtered = systemLogs.filter((line) => {
    const upper = line.toUpperCase();
    if (logFilter === "warn" && !upper.includes("WARN") && !upper.includes("ERROR") && !upper.includes("ERRO")) {
      return false;
    }
    if (logFilter === "info" && (upper.includes("WARN") || upper.includes("ERROR") || upper.includes("ERRO"))) {
      return false;
    }
    if (query && !line.toLowerCase().includes(query)) {
      return false;
    }
    return true;
  });

  if (filtered.length === 0) {
    stream.innerHTML = `<div class="log-empty">${t("logsEmpty")}</div>`;
    return;
  }

  const wasNearBottom = stream.scrollHeight - stream.scrollTop - stream.clientHeight < 60;
  stream.innerHTML = "";
  const frag = document.createDocumentFragment();
  filtered.forEach((line) => {
    const div = document.createElement("div");
    const upper = line.toUpperCase();
    div.className = "log-line";
    if (upper.includes("ERROR") || upper.includes("ERRO")) {
      div.classList.add("lvl-err");
    } else if (upper.includes("WARN")) {
      div.classList.add("lvl-warn");
    }
    div.textContent = line;
    frag.appendChild(div);
  });
  stream.appendChild(frag);
  if (wasNearBottom) {
    stream.scrollTop = stream.scrollHeight;
  }
}

// --------------------------------------------------------------------------
// Eventos da UI & Atalhos de Teclado
// --------------------------------------------------------------------------

buildCassette();
initTheme();
initLang();

el("tabCockpit").addEventListener("click", () => setActiveTab("cockpit"));
el("tabLogs").addEventListener("click", () => setActiveTab("logs"));

// Seletor de plataforma (Zwift | MyWhoosh)
document.querySelectorAll("#platformSwitchGroup .platform-pill").forEach((btn) => {
  btn.addEventListener("click", () => {
    const mode = btn.dataset.platform;
    if (!mode || latestState?.config?.platform_mode === mode) return;
    post("/api/platform", { mode });
  });
});

// Controles do motor MyWhoosh
document.querySelectorAll("#mywhooshShiftGroup .seg-pill").forEach((btn) => {
  btn.addEventListener("click", () => {
    const shiftMode = btn.dataset.shiftMode;
    if (!shiftMode || latestState?.config?.mywhoosh_shift_mode === shiftMode) return;
    post("/api/mywhoosh/settings", { shift_mode: shiftMode });
  });
});

const chkMwDirconEl = el("chkMywhooshDircon");
if (chkMwDirconEl) {
  chkMwDirconEl.addEventListener("change", (e) => {
    post("/api/mywhoosh/settings", { dircon_enabled: e.target.checked });
  });
}

el("btnLang").addEventListener("click", () => {
  applyLang(currentLang === "pt" ? "en" : "pt");
});

el("btnTheme").addEventListener("click", () => {
  const current = document.documentElement.getAttribute("data-theme") || "light";
  applyTheme(current === "light" ? "dark" : "light");
});

// Modal de Configurações
function updateGradePresetHighlight() {
  const minVal = parseFloat(String(el("setMinGrade").value || "").replace(",", "."));
  const maxVal = parseFloat(String(el("setMaxGrade").value || "").replace(",", "."));
  document.querySelectorAll(".grade-preset-btn").forEach((btn) => {
    const pMin = Number(btn.dataset.min);
    const pMax = Number(btn.dataset.max);
    const matches =
      !Number.isNaN(minVal) &&
      !Number.isNaN(maxVal) &&
      Math.abs(minVal - pMin) < 0.05 &&
      Math.abs(maxVal - pMax) < 0.05;
    btn.classList.toggle("active", matches);
  });
}

function syncSettingsQuickIds(state) {
  const devices = state?.devices;
  const isSim = Boolean(state?.config?.simulator_mode);

  const btnTrainer = el("btnUseCurrentTrainerId");
  if (btnTrainer) {
    const tid = !isSim && devices?.trainer_connected ? Number(devices.trainer_device_id || 0) : 0;
    if (tid > 0) {
      btnTrainer.textContent = t("useCurrentId", tid);
      btnTrainer.dataset.deviceId = String(tid);
      btnTrainer.classList.remove("hidden");
    } else {
      btnTrainer.classList.add("hidden");
    }
  }

  const btnHrm = el("btnUseCurrentHrmId");
  if (btnHrm) {
    const hid = !isSim && devices?.hrm_connected ? Number(devices.hrm_device_id || 0) : 0;
    if (hid > 0) {
      btnHrm.textContent = t("useCurrentId", hid);
      btnHrm.dataset.deviceId = String(hid);
      btnHrm.classList.remove("hidden");
    } else {
      btnHrm.classList.add("hidden");
    }
  }
}

function formatGradeInput(val, fallback) {
  const n = Number(val ?? fallback);
  if (!Number.isFinite(n)) return fallback.toFixed(1);
  return (Object.is(n, -0) || n === 0 ? 0 : n).toFixed(1);
}

function syncSettingsFormFromConfig(cfg) {
  const c = cfg || {};
  el("setMinGrade").value = formatGradeInput(c.min_grade_pct, -10.0);
  el("setMaxGrade").value = formatGradeInput(c.max_grade_pct, 16.0);
  el("setAdvertisedName").value = c.advertised_name || "KICKR CORE 0001";
  el("setAntTrainerId").value = String(c.preferred_ant_device_id ?? 0);
  el("setAntHrmId").value = String(c.preferred_hrm_device_id ?? 0);
  updateGradePresetHighlight();
}

// Abas das configurações. O formulário é um só: trocar de aba não descarta edições.
let settingsTab = "trainer";

function setSettingsTab(name) {
  settingsTab = name;
  document.querySelectorAll("#settingsTabs [data-settings-tab]").forEach((tab) => {
    const selected = tab.dataset.settingsTab === name;
    tab.classList.toggle("active", selected);
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
  });
  document.querySelectorAll("[data-settings-panel]").forEach((panel) => {
    panel.classList.toggle("hidden", panel.dataset.settingsPanel !== name);
  });
  // "Restaurar padrões" age só na aba visível; as demais não têm padrões a restaurar.
  el("btnSettingsReset").classList.toggle("hidden", name !== "trainer" && name !== "connection");
  if (gsCapture) {
    gsCapture = null;
    syncGlobalShift();
  }
}

function settingsTabForKey(names, current, key) {
  const i = names.indexOf(current);
  if (key === "ArrowRight") return names[(i + 1) % names.length];
  if (key === "ArrowLeft") return names[(i - 1 + names.length) % names.length];
  if (key === "Home") return names[0];
  if (key === "End") return names.at(-1);
  return null;
}

el("settingsTabs").addEventListener("click", (e) => {
  const tab = e.target.closest("[data-settings-tab]");
  if (tab) setSettingsTab(tab.dataset.settingsTab);
});

el("settingsTabs").addEventListener("keydown", (e) => {
  const tabs = [...document.querySelectorAll("#settingsTabs [data-settings-tab]:not(.hidden)")];
  const next = settingsTabForKey(tabs.map((tab) => tab.dataset.settingsTab), settingsTab, e.key);
  if (!next) return;
  e.preventDefault();
  setSettingsTab(next);
  tabs.find((tab) => tab.dataset.settingsTab === next).focus();
});

// Campo inválido numa aba oculta bloquearia o Salvar sem aviso: abre a aba do primeiro.
el("settingsForm").addEventListener(
  "invalid",
  (e) => {
    if (e.target !== el("settingsForm").querySelector("input:invalid")) return;
    setSettingsTab(e.target.closest("[data-settings-panel]").dataset.settingsPanel);
  },
  true,
);

function openSettingsModal() {
  if (settingsSaveTimer) {
    clearTimeout(settingsSaveTimer);
    settingsSaveTimer = null;
  }
  syncSettingsFormFromConfig(latestState?.config);
  if (latestState) {
    syncSettingsQuickIds(latestState);
    el("settingsRestartBanner").classList.toggle("hidden", !latestState.restart_required);
  }
  el("btnSettingsSave").textContent = t("btnSave");
  gsCapture = null;
  syncGlobalShift();
  syncZoneSettings();
  suggestZwiftFtp();
  refreshGlobalShiftStatus();
  clearInterval(gsStatusTimer);
  gsStatusTimer = setInterval(refreshGlobalShiftStatus, 2000);
  settingsOpen = true;
  el("settingsModal").classList.remove("hidden");
  document.querySelector("#settingsTabs .active").focus();
}

function closeSettingsModal(restoreFocus = false) {
  if (settingsSaveTimer) {
    clearTimeout(settingsSaveTimer);
    settingsSaveTimer = null;
  }
  settingsOpen = false;
  gsCapture = null;
  clearInterval(gsStatusTimer);
  gsStatusTimer = null;
  el("settingsModal").classList.add("hidden");
  el("btnSettingsSave").textContent = t("btnSave");
  if (restoreFocus) {
    el("btnSettings")?.focus();
  }
}

el("btnSettings").addEventListener("click", () => {
  if (settingsOpen) {
    closeSettingsModal();
  } else {
    openSettingsModal();
  }
});

el("btnSettingsClose").addEventListener("click", () => closeSettingsModal(true));
el("btnSettingsCancel").addEventListener("click", () => closeSettingsModal(true));

el("settingsModal").addEventListener("click", (e) => {
  if (e.target === el("settingsModal")) {
    closeSettingsModal();
  }
});

document.querySelectorAll(".grade-preset-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    el("setMinGrade").value = formatGradeInput(btn.dataset.min, -10.0);
    el("setMaxGrade").value = formatGradeInput(btn.dataset.max, 16.0);
    updateGradePresetHighlight();
  });
});

el("setMinGrade").addEventListener("input", updateGradePresetHighlight);
el("setMaxGrade").addEventListener("input", updateGradePresetHighlight);

el("btnUseCurrentTrainerId").addEventListener("click", () => {
  const id = Number(el("btnUseCurrentTrainerId").dataset.deviceId || 0);
  if (id > 0) el("setAntTrainerId").value = String(id);
});

el("btnUseCurrentHrmId").addEventListener("click", () => {
  const id = Number(el("btnUseCurrentHrmId").dataset.deviceId || 0);
  if (id > 0) el("setAntHrmId").value = String(id);
});

el("btnSettingsReset").addEventListener("click", () => {
  if (settingsTab === "trainer") {
    el("setMinGrade").value = "-10.0";
    el("setMaxGrade").value = "16.0";
    updateGradePresetHighlight();
  } else if (settingsTab === "connection") {
    el("setAdvertisedName").value = "KICKR CORE 0001";
    el("setAntTrainerId").value = "0";
    el("setAntHrmId").value = "0";
  }
});

el("settingsForm").addEventListener("submit", async (e) => {
  e.preventDefault();
  const minG = parseFloat(String(el("setMinGrade").value || "").replace(",", "."));
  const maxG = parseFloat(String(el("setMaxGrade").value || "").replace(",", "."));
  if (Number.isNaN(minG) || Number.isNaN(maxG)) return;

  const antIdRaw = parseInt(String(el("setAntTrainerId").value || "0"), 10);
  const hrmIdRaw = parseInt(String(el("setAntHrmId").value || "0"), 10);
  const antId = Number.isNaN(antIdRaw) ? 0 : Math.min(65535, Math.max(0, antIdRaw));
  const hrmId = Number.isNaN(hrmIdRaw) ? 0 : Math.min(65535, Math.max(0, hrmIdRaw));

  const clampedMin = Math.min(0, Math.max(-25, minG));
  const payload = {
    min_grade_pct: clampedMin === 0 ? 0 : clampedMin,
    max_grade_pct: Math.min(30, Math.max(2, maxG)),
    advertised_name: String(el("setAdvertisedName").value || "").trim(),
    preferred_ant_device_id: antId,
    preferred_hrm_device_id: hrmId,
  };

  const snap = await post("/api/settings", payload);
  if (!snap) return;

  syncSettingsFormFromConfig(snap.config);
  const saveBtn = el("btnSettingsSave");
  saveBtn.textContent = t("btnSaved");

  if (settingsSaveTimer) {
    clearTimeout(settingsSaveTimer);
  }
  const needsRestart = Boolean(snap.restart_required);
  settingsSaveTimer = setTimeout(() => {
    settingsSaveTimer = null;
    saveBtn.textContent = t("btnSave");
    if (!needsRestart && settingsOpen) {
      closeSettingsModal(true);
    }
  }, 650);
});

el("btnRecord").addEventListener("click", () => post("/api/recording/toggle"));
el("btnShiftDown").addEventListener("click", () => post("/api/shift", { delta: -1 }));
el("btnShiftUp").addEventListener("click", () => post("/api/shift", { delta: 1 }));

document.querySelectorAll(".preset-tile").forEach((btn) => {
  btn.addEventListener("click", () => {
    const val = Number(btn.dataset.factor);
    updateSliderVisual(val);
    post("/api/gear-factor", { gear_factor: val });
  });
});

el("factorSlider").addEventListener("input", (e) => {
  const val = Number(e.target.value);
  updateSliderVisual(val);
  el("factorBadge").textContent = `${val.toFixed(2)}×`;
  el("factorInline").textContent = val.toFixed(2);
});

el("factorSlider").addEventListener("change", (e) => {
  post("/api/gear-factor", { gear_factor: Number(e.target.value) });
});

el("customFactorForm").addEventListener("submit", (e) => {
  e.preventDefault();
  const input = el("customFactorInput");
  const raw = String(input.value || "").replace(",", ".");
  const val = parseFloat(raw);
  if (!Number.isNaN(val) && val >= 0.25 && val <= 4.0) {
    post("/api/gear-factor", { gear_factor: val });
    input.value = "";
    input.blur();
  }
});

document.querySelectorAll("#controlModeGroup .seg-pill").forEach((btn) => {
  btn.addEventListener("click", () => {
    post("/api/control-mode", { control_mode: btn.dataset.mode });
  });
});

function cancelWeightEdit() {
  weightDirty = false;
  if (latestState) {
    render(latestState);
  }
}

el("riderWeightInput").addEventListener("input", () => {
  weightDirty = true;
});
el("bikeWeightInput").addEventListener("input", () => {
  weightDirty = true;
});
el("riderWeightInput").addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.target.blur();
    cancelWeightEdit();
  }
});
el("bikeWeightInput").addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    e.target.blur();
    cancelWeightEdit();
  }
});

document.querySelectorAll("#weightModeGroup .seg-pill").forEach((btn) => {
  btn.addEventListener("click", async () => {
    const wantManual = btn.dataset.weightMode === "manual";
    const currentlyManual = Boolean(latestState?.config?.use_custom_weight);
    if (wantManual === currentlyManual) return;
    weightDirty = false;
    await post("/api/weight", { use_custom_weight: wantManual });
    if (wantManual) {
      const riderEl = el("riderWeightInput");
      if (riderEl) {
        riderEl.focus();
        riderEl.select();
      }
    }
  });
});

el("weightForm").addEventListener("submit", async (e) => {
  e.preventDefault();
  if (!latestState?.config?.use_custom_weight) return;
  const riderEl = el("riderWeightInput");
  const bikeEl = el("bikeWeightInput");
  const rw = parseFloat(String(riderEl.value || "").replace(",", "."));
  const bw = parseFloat(String(bikeEl.value || "").replace(",", "."));
  if (Number.isNaN(rw) || Number.isNaN(bw)) return;
  const clampedRw = Math.min(250, Math.max(30, rw));
  const clampedBw = Math.min(50, Math.max(2, bw));
  weightDirty = false;
  riderEl.blur();
  bikeEl.blur();
  await post("/api/weight", {
    rider_weight_kg: clampedRw,
    bike_weight_kg: clampedBw,
    use_custom_weight: true,
  });
  const btn = el("btnWeightSave");
  if (btn) {
    btn.textContent = t("btnSaved");
    setTimeout(() => {
      btn.textContent = t("btnSave");
    }, 1200);
  }
});

el("btnHrmToggle").addEventListener("click", () => {
  const currentlyEnabled = latestState ? Boolean(latestState.config.hrm_enabled) : true;
  post("/api/hrm", { enabled: !currentlyEnabled });
});

el("chkSimulator").addEventListener("change", (e) => {
  post("/api/simulator", { enabled: e.target.checked });
});

el("btnAntRescan").addEventListener("click", () => post("/api/ant/rescan"));

el("btnBleToggle").addEventListener("click", () => {
  const bleState = latestState?.devices?.ble_controller_state || "idle";
  if (bleState === "disconnecting") {
    return;
  }
  if (bleState !== "idle") {
    disarmBleConfirm();
    post("/api/ble/disconnect");
    return;
  }
  const isMywhoosh = latestState?.config?.platform_mode === "mywhoosh";
  if (!isMywhoosh && latestState?.devices?.zwift_connected && !bleConfirmArmed) {
    bleConfirmArmed = true;
    bleConfirmTimer = setTimeout(() => {
      disarmBleConfirm();
      if (latestState) render(latestState);
    }, 6000);
    render(latestState);
    return;
  }
  disarmBleConfirm();
  post("/api/ble/connect");
});

// Filtros da aba Logs
document.querySelectorAll("#logFilterGroup .seg-pill").forEach((btn) => {
  btn.addEventListener("click", () => {
    logFilter = btn.dataset.filter;
    document.querySelectorAll("#logFilterGroup .seg-pill").forEach((b) => {
      b.classList.toggle("active", b === btn);
    });
    renderLogs();
  });
});

el("logSearchInput").addEventListener("input", (e) => {
  logQuery = e.target.value || "";
  renderLogs();
});

el("btnCopyLogs").addEventListener("click", async () => {
  const btn = el("btnCopyLogs");
  try {
    await navigator.clipboard.writeText(systemLogs.join("\n"));
    btn.textContent = t("btnCopied");
    setTimeout(() => {
      btn.textContent = t("btnCopy");
    }, 1500);
  } catch (_) {}
});

// Zonas de treino: só cor (barra no card + selo Zn), como num ciclocomputador.
const zoneSmoother = window.trainerShiftZones?.createSmoother(3);

function paintZone(valueId, tagId, zone, color) {
  const tile = el(valueId)?.closest(".metric-tile");
  const tag = el(tagId);
  if (!tile || !tag) return;
  tile.classList.toggle("zoned", Boolean(zone));
  tag.classList.toggle("hidden", !zone);
  if (zone) {
    tile.style.setProperty("--zone", color);
    tag.textContent = `Z${zone}`;
  } else {
    tile.style.removeProperty("--zone");
  }
}

function paintZones(state) {
  const zones = window.trainerShiftZones;
  if (!zones || !zoneSmoother) return;
  const cfg = state.config || {};
  const tel = state.telemetry || {};
  const riding = state.devices?.trainer_connected;
  const watts = zoneSmoother(riding ? Number(tel.power_watts) : NaN, Date.now() / 1000);
  const pz = riding ? zones.powerZone(watts, cfg.ftp_w) : null;
  paintZone("valPower", "zonePower", pz, zones.powerColor(pz));
  const hz = state.devices?.hrm_connected ? zones.hrZone(Number(tel.heart_rate_bpm), cfg.max_hr_bpm) : null;
  paintZone("valHeartRate", "zoneHr", hz, zones.hrColor(hz));
}

function syncZoneSettings() {
  const cfg = latestState?.config || {};
  if (document.activeElement !== el("setFtp")) el("setFtp").value = String(cfg.ftp_w || 0);
  if (document.activeElement !== el("setMaxHr")) el("setMaxHr").value = String(cfg.max_hr_bpm || 0);
}

async function saveZones() {
  const int = (id) => Math.round(Number(String(el(id).value || "0").replace(",", ".")) || 0);
  const ftp = int("setFtp");
  const hr = int("setMaxHr");
  await post("/api/zones", {
    ftp_w: ftp >= 50 && ftp <= 600 ? ftp : 0,
    max_hr_bpm: hr >= 100 && hr <= 230 ? hr : 0,
  });
  syncZoneSettings();
}

async function suggestZwiftFtp() {
  const btn = el("btnUseZwiftFtp");
  btn.classList.add("hidden");
  if (getDemoBackend()) return;
  try {
    const res = await fetch("/api/route-log/0");
    const ftp = res.ok ? (await res.json()).ftp : null;
    if (ftp > 0 && ftp !== latestState?.config?.ftp_w) {
      btn.textContent = t("useZwiftFtp", ftp);
      btn.dataset.ftp = String(ftp);
      btn.classList.remove("hidden");
    }
  } catch (_) {}
}

el("setFtp").addEventListener("change", saveZones);
el("setMaxHr").addEventListener("change", saveZones);
el("btnUseZwiftFtp").addEventListener("click", () => {
  el("setFtp").value = el("btnUseZwiftFtp").dataset.ftp || "0";
  el("btnUseZwiftFtp").classList.add("hidden");
  saveZones();
});

// Saúde do sinal ANT+ (perda de pacotes, confirmação de comandos, filtros de potência)
function signalRows(rows) {
  return rows
    .map(([label, value]) => `<div><dt>${t(label)}</dt><dd>${value}</dd></div>`)
    .join("");
}

function renderSignal(sig, mode) {
  const quality = (q) => t("sigQuality")[q] ?? q;
  const pct = (link) => (link.loss_pct == null ? "—" : `${link.loss_pct.toFixed(1)}%`);
  const hz = (link) => (link.packets ? `${link.rate_hz.toFixed(1)} Hz` : "—");
  const ms = (v) => (v == null ? "—" : `${v} ms`);
  const chip = (id, link, visible) => {
    const node = el(id);
    node.classList.toggle("hidden", !visible || link.quality === "none");
    node.className = node.className.replace(/\bsig-(good|fair|poor)\b/g, "").trim();
    if (visible && link.quality !== "none") {
      node.classList.add(`sig-${link.quality}`);
      node.textContent = `${quality(link.quality)} · ${pct(link)}`;
    }
  };
  const summary = el("sigSummary");
  summary.className = "soft-chip";
  if (mode !== "live" || !sig) {
    summary.textContent = t(mode === "demo" ? "sigDemo" : "sigSim");
    ["sigFec", "sigHrm", "sigTx", "sigFilters"].forEach((id) => (el(id).innerHTML = ""));
    el("sigChipTrainer").classList.add("hidden");
    el("sigChipHrm").classList.add("hidden");
    return;
  }
  summary.textContent = t("sigSummary", quality(sig.fec.quality));
  if (sig.fec.quality !== "none") summary.classList.add(`sig-${sig.fec.quality}`);
  el("sigFec").innerHTML = signalRows([
    ["sigLoss", `${pct(sig.fec)} (${sig.fec.missed}/${sig.fec.packets + sig.fec.missed})`],
    ["sigRate", hz(sig.fec)],
    ["sigLast", sig.last_packet_s == null ? "—" : t("sigAgo", sig.last_packet_s)],
    ["sigSearches", sig.searches],
    ["sigRestarts", sig.stick_restarts],
  ]);
  el("sigHrm").innerHTML = signalRows([
    ["sigLoss", `${pct(sig.hrm)} (${sig.hrm.missed}/${sig.hrm.packets + sig.hrm.missed})`],
    ["sigRate", hz(sig.hrm)],
  ]);
  el("sigTx").innerHTML = signalRows([
    ["sigAcked", `${sig.tx_acked} / ${sig.tx_failed}`],
    ["sigAck", sig.ack_ms == null ? "—" : `${ms(sig.ack_ms)} · ${ms(sig.ack_ms_max)}`],
    ["sigShift", ms(sig.shift_ms)],
  ]);
  el("sigFilters").innerHTML = signalRows([
    ["sigZero", sig.zero_filtered],
    ["sigAccum", sig.accum_recovered],
    ["sigFrozen", sig.frozen],
  ]);
  chip("sigChipTrainer", sig.fec, Boolean(latestState?.devices?.trainer_connected));
  chip("sigChipHrm", sig.hrm, Boolean(latestState?.devices?.hrm_connected));
}

async function refreshSignal() {
  if (getDemoBackend()) return renderSignal(null, "demo");
  if (latestState?.config?.simulator_mode) return renderSignal(null, "sim");
  try {
    const res = await fetch("/api/signal");
    if (res.ok) renderSignal(await res.json(), "live");
  } catch (_) {}
}

el("btnSignalReset").addEventListener("click", async () => {
  try {
    const res = await fetch("/api/signal/reset", { method: "POST" });
    if (res.ok) renderSignal(await res.json(), "live");
  } catch (_) {}
});

// Troca de marcha global (teclado/gamepad com o jogo em primeiro plano)
const GS_DEFAULT = {
  keyboard: true,
  up_key: 0xdd,
  down_key: 0xdb,
  game_only: true,
  gamepad: true,
  pad_up: "rb",
  pad_down: "lb",
};
let gsCapture = null;
let gsStatusTimer = null;

function vkName(vk) {
  const named = {
    0x08: "Backspace", 0x09: "Tab", 0x0d: "Enter", 0x20: "Space", 0x21: "Page Up", 0x22: "Page Down",
    0x23: "End", 0x24: "Home", 0x25: "←", 0x26: "↑", 0x27: "→", 0x28: "↓", 0x2d: "Insert", 0x2e: "Delete",
    0x6a: "Num *", 0x6b: "Num +", 0x6d: "Num -", 0x6e: "Num .", 0x6f: "Num /",
    0xad: "Mute", 0xae: "Volume -", 0xaf: "Volume +", 0xb0: "Next track", 0xb1: "Previous track",
    0xb2: "Stop", 0xb3: "Play/Pause", 0xba: ";", 0xbb: "=", 0xbc: ",", 0xbd: "-", 0xbe: ".", 0xbf: "/",
    0xc0: "`", 0xdb: "[", 0xdc: "\\", 0xdd: "]", 0xde: "'",
  };
  if (named[vk]) return named[vk];
  if ((vk >= 0x30 && vk <= 0x39) || (vk >= 0x41 && vk <= 0x5a)) return String.fromCharCode(vk);
  if (vk >= 0x60 && vk <= 0x69) return `Num ${vk - 0x60}`;
  if (vk >= 0x70 && vk <= 0x87) return `F${vk - 0x6f}`;
  return `VK 0x${vk.toString(16).toUpperCase().padStart(2, "0")}`;
}

function globalShiftConfig() {
  return { ...GS_DEFAULT, ...(latestState?.config?.global_shift || {}) };
}

function syncGlobalShift() {
  const g = globalShiftConfig();
  el("gsKeyboard").checked = g.keyboard;
  el("gsGamepad").checked = g.gamepad;
  el("gsGameOnly").checked = g.game_only;
  el("gsPadUp").value = g.pad_up;
  el("gsPadDown").value = g.pad_down;
  document.querySelectorAll(".gs-key").forEach((btn) => {
    const capturing = gsCapture === btn.dataset.slot;
    btn.classList.toggle("capturing", capturing);
    btn.textContent = capturing ? t("gsPress") : vkName(g[btn.dataset.slot]);
  });
}

async function saveGlobalShift(change) {
  const next = { ...globalShiftConfig(), ...change };
  // Mesma tecla/botão nos dois sentidos: troca os dois de lugar.
  for (const [a, b] of [["up_key", "down_key"], ["pad_up", "pad_down"]]) {
    if (next[a] === next[b]) {
      const old = globalShiftConfig();
      if (a in change) next[b] = old[a];
      else next[a] = old[b];
    }
  }
  await post("/api/global-shift", next);
  syncGlobalShift();
}

async function refreshGlobalShiftStatus() {
  const status = el("gsStatus");
  if (getDemoBackend()) {
    status.textContent = "";
    return;
  }
  try {
    const res = await fetch("/api/global-shift/status");
    if (!res.ok) return;
    const s = await res.json();
    status.textContent = t("gsStatus", s.keyboard_active, s.gamepad_slot);
  } catch (_) {}
}

el("gsKeyboard").addEventListener("change", (e) => saveGlobalShift({ keyboard: e.target.checked }));
el("gsGamepad").addEventListener("change", (e) => saveGlobalShift({ gamepad: e.target.checked }));
el("gsGameOnly").addEventListener("change", (e) => saveGlobalShift({ game_only: e.target.checked }));
document.querySelectorAll(".gs-pad").forEach((sel) => {
  sel.addEventListener("change", () => saveGlobalShift({ [sel.dataset.slot]: sel.value }));
});
document.querySelectorAll(".gs-key").forEach((btn) => {
  btn.addEventListener("click", () => {
    gsCapture = gsCapture === btn.dataset.slot ? null : btn.dataset.slot;
    syncGlobalShift();
  });
});

window.addEventListener(
  "keydown",
  (e) => {
    if (!gsCapture) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    const slot = gsCapture;
    gsCapture = null;
    const vk = Number(e.keyCode) || 0;
    if (e.key === "Escape" || vk < 1 || vk > 254 || [0x10, 0x11, 0x12, 0x5b, 0x5c].includes(vk)) {
      syncGlobalShift();
      return;
    }
    saveGlobalShift({ [slot]: vk });
  },
  true,
);

// Atalhos de teclado globais
window.addEventListener("keydown", (e) => {
  if (settingsOpen) {
    if (e.key === "Escape") {
      e.preventDefault();
      closeSettingsModal(true);
    }
    return;
  }

  if (e.target && (e.target.tagName === "INPUT" || e.target.tagName === "TEXTAREA")) return;

  const gs = globalShiftConfig();
  if (gs.keyboard && e.keyCode === gs.up_key) {
    e.preventDefault();
    post("/api/shift", { delta: 1 });
  } else if (gs.keyboard && e.keyCode === gs.down_key) {
    e.preventDefault();
    post("/api/shift", { delta: -1 });
  } else if (e.key === ",") {
    e.preventDefault();
    openSettingsModal();
  } else if (e.key === "ArrowRight" || e.key === "]") {
    e.preventDefault();
    post("/api/shift", { delta: 1 });
  } else if (e.key === "ArrowLeft" || e.key === "[") {
    e.preventDefault();
    post("/api/shift", { delta: -1 });
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    if (latestState) {
      const next = Math.min(4.0, Math.round((latestState.config.gear_factor + 0.05) * 100) / 100);
      post("/api/gear-factor", { gear_factor: next });
    }
  } else if (e.key === "ArrowDown") {
    e.preventDefault();
    if (latestState) {
      const next = Math.max(0.25, Math.round((latestState.config.gear_factor - 0.05) * 100) / 100);
      post("/api/gear-factor", { gear_factor: next });
    }
  } else if (e.key === "l" || e.key === "L") {
    e.preventDefault();
    post("/api/recording/toggle");
  } else if (e.key === "1") {
    setActiveTab("cockpit");
  } else if (e.key === "2") {
    setActiveTab("logs");
  }
});

// Inicialização
if (window.trainerShiftDesktop && window.ipc) {
  const button = el("btnHud");
  const settings = el("hudSettings");
  const fields = [...settings.querySelectorAll('input[type="checkbox"]:not(#hudLocked)')];
  const key = "zwiftant-hud";
  try {
    const saved = JSON.parse(localStorage.getItem(key));
    el("hudLocked").checked = saved?.locked === true;
    if (saved?.layout === "compact") el("hudLayout").value = "compact";
    if (Number.isFinite(saved?.alpha)) el("hudAlpha").value = saved.alpha;
    if (saved?.fields?.length === fields.length && saved.fields.some(Boolean)) {
      fields.forEach((box, i) => { box.checked = saved.fields[i]; });
    }
  } catch { /* Fall back to the default bar. */ }
  settings.addEventListener("input", (event) => {
    if (!fields.some(box => box.checked)) event.target.checked = true;
    localStorage.setItem(key, JSON.stringify({
      layout: el("hudLayout").value,
      locked: el("hudLocked").checked,
      alpha: Number(el("hudAlpha").value),
      fields: fields.map(box => box.checked),
    }));
  });
  window.setHudState = (visible, failed) => {
    window.routeHudVisible = visible;
    window.updateRouteHud?.();
    button.dataset.i18n = visible ? "hudHide" : "hudShow";
    button.textContent = t(button.dataset.i18n);
    button.setAttribute("aria-pressed", String(visible));
    button.disabled = false;
    if (failed) window.alert(t("hudError"));
  };
  button.onclick = () => {
    button.disabled = true;
    window.ipc.postMessage(button.dataset.i18n === "hudHide" ? "hud:hide" : "hud:show");
  };
  button.classList.remove("hidden");
  el("setTabHud").classList.remove("hidden");
  const routes = document.createElement("script");
  routes.src = "/routes.js";
  document.head.append(routes);
  window.ipc.postMessage("hud:status");
}

updateSliderVisual(1.0);
renderPowerWave([]);
fetchState();
connectWebSocket();
fetchLogs();
setInterval(fetchLogs, 1500);
refreshSignal();
setInterval(refreshSignal, 1000);
