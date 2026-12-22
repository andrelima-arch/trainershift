# TrainerShift

**Easy virtual shifting for ANT+ FE-C trainers. Works with Zwift.** *(formerly ZwiftANT)*

[Ler em Português (PT-BR)](README.pt-BR.md) · [Download `trainershift.exe`](https://github.com/andrelima-arch/trainershift/releases/latest) · [Simulator Preview](https://andrelima-arch.github.io/trainershift/demo/)

Use **Zwift's 24 native virtual gears** on any **ANT+ FE-C smart trainer** on Windows — single portable executable, 100% local, no installer.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/cockpit-en-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/cockpit-en-light.png">
    <img alt="TrainerShift Desktop Cockpit" src="docs/images/cockpit-en-light.png" width="100%">
  </picture>
</p>

## What You Need

- **Windows 10 / 11 (64-bit)** running Zwift on the same PC
- **ANT+ USB dongle** (`USB Stick 2` or `USB-m`, works with official `libusb0` or WinUSB/Zadig)
- **Any ANT+ FE-C smart trainer** (+ optional ANT+ Heart Rate Monitor)
- **Zwift Play / Zwift Click** (optional — you can also shift with the keyboard, a remote, a gamepad or on-screen buttons)

> **Scope:** Simulation + 24 Virtual Gears for ANT+ FE-C trainers. ERG mode (structured watts) and Bluetooth-only trainers are not supported.

## What You Get

- **24 virtual gears on an ANT+ trainer:** TrainerShift appears in Zwift as a Wi-Fi trainer and turns gear + road grade into trainer resistance.
- **Shift your way:** Zwift Play / Click in the game, the on-screen buttons, or, with Zwift in front, `]` / `[`, a page-turner remote or a gamepad (RB / LB).
- **Windows HUD:** a metrics bar plus Map, Elevation and Climb panels that follow your Zwift route, climbs included.
- **Training zones:** power and heart rate coloured by zone, as on a bike computer.
- **Signal health:** ANT+ packet loss, trainer response time and power filters at a glance.
- **Automatic ride log** for every session, 100% local.

## Quick Start (3 Steps)

1. **Download & launch:** put [`trainershift.exe`](https://github.com/andrelima-arch/trainershift/releases/latest) in its own folder (e.g. `C:\TrainerShift\`), plug in your ANT+ USB dongle, double-click `trainershift.exe`, and spin the pedals until **ANT+ USB** and **Smart Trainer FE-C** turn green.
   - *Windows SmartScreen notice:* unsigned open-source binary — click **More info → Run anyway** (or verify `SHA256SUMS.txt`).
2. **Pair in Zwift:** open **Paired Devices** and select **`KICKR CORE 0001`** with the **Wi-Fi / Network** icon for **Power**, **Cadence**, and **Controllable** (and optionally **Heart Rate**). Pair **Zwift Play / Click** directly inside Zwift **Controls**.
3. **Ride & shift:** shift gears `1–24` with Zwift Play / Click, `←` / `→` in the TrainerShift window, or `]` / `[` with Zwift in front. Leave your bike chain in one quiet gear and adjust **Gear Ratio Factor** (`0.25×`–`4.00×`) so gear `11` feels neutral on flat roads.

---

## Windows HUD & Route Panels

<p align="center">
  <img alt="TrainerShift HUD bar with the Map, Elevation and Climb panels on Road to Sky" src="docs/images/hud-en.png" width="100%">
</p>

- **Metrics bar:** power, cadence, heart rate, gear, grade and W/kg. Click **Show HUD** on the telemetry card, then pick the layout, metrics and opacity in **Settings → HUD**. With training zones on, power, W/kg and heart rate take the zone colour.
- **Route panels:** turn on **Map**, **Elevation** and **Climb** separately in **Settings → Route · HUD**. Expand each panel's options for fields, size, opacity and map zoom.
- **Placement:** drag the bar or any panel. **Lock position** passes clicks through to the game. The HUD stays up when TrainerShift is minimized, **Hide HUD** closes it, and showing it again in the same session restores its last position. Preferences are saved automatically.
- If exclusive fullscreen covers the HUD, use windowed or borderless mode. Metrics from sensors paired directly with MyWhoosh may be unavailable to TrainerShift.

<details>
<summary><strong>How the route and climbs are found</strong></summary>

- **Source:** Zwift's own log, in `%LOCALAPPDATA%/Zwift/logs` on current builds or `Documents/Zwift/Logs` on older ones (the most recently written wins). For a custom location, set `TRAINERSHIFT_ZWIFT_DIR` to the folder containing `Logs`. No screen capture and no trainer commands are involved.
- **Route:** recognised when you pick it in Zwift (by its route hash), so the panels show it during the lead-in. Checkpoint 1 is the start line and laps are counted. A known route stays on screen when you stop and clears when the ride ends.
- **Position:** between checkpoints, a power model calibrated on the real checkpoint spacing. Turns, stops and drafting can still affect accuracy.
- **Route changes:** if you switch routes mid-ride, join another rider or the route is switched off (a U-turn, for example), the panels follow straight away, show "Heading to the route" instead of a lead-in, and switch to any route whose checkpoints start arriving. Joining a pace partner (or any rider) on another route shows the new route and your position on it at once, from the checkpoint Zwift logs for the drop-in.
- **Climbs:** grade and ascent come from offline [zwift-data 2.2.1](https://github.com/andipaetzold/zwift-data) profiles (MIT), including named KOMs such as Alpe du Zwift. Other climbs need at least 250 m, 10 m of gain and a 2% average. Outside a climb, the Climb panel previews the next 500 m and suggests the virtual gear that holds your target cadence (default 90 rpm, adjustable) at your current power. Routes without a profile still show distance and total ascent from Zwift's log.
- **Replay:** to try a previous ride, choose **Replay** and an archived log (up to nine) with checkpoints. It runs at 10× in the route panels only; switch back to **Live** for your ride.

</details>

## Training Zones

In **Settings → Training zones**, enter your **FTP** and **max heart rate** (0 turns either off). If Zwift's log has your FTP, Settings offers to use it.

| Zone | Power (% of FTP) | Heart rate (% of max HR) |
| :---: | :---: | :---: |
| Z1 | < 60 | < 60 |
| Z2 | 60–75 | 60–69 |
| Z3 | 76–89 | 70–79 |
| Z4 | 90–104 | 80–89 |
| Z5 | 105–118 | ≥ 90 |
| Z6 | ≥ 119 | — |

Power uses Zwift's six zones from a 3 s average, so the colour does not flicker. The cockpit cards get a coloured bar and a `Z1`–`Z6` badge; on the HUD the number itself takes the zone colour.

## Signal Health

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/signal-en-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/signal-en-light.png">
    <img alt="Signal health panel" src="docs/images/signal-en-light.png" width="100%">
  </picture>
</p>

The **Logs** tab shows, for the last 30 s, ANT+ packet loss and received rate for the trainer and heart-rate strap, how long the trainer takes to confirm commands (and gear or grade changes), and how often the power filters stepped in (isolated 0 W held, power recovered from accumulated energy, frozen buffer zeroed). The Devices card shows the same quality as a badge.

## More Details

<details>
<summary><strong>Visual setup guide, architecture &amp; themes</strong></summary>

### Architecture

TrainerShift reads your ANT+ FE-C trainer (and optional ANT+ HRM on Channel 1) over USB, translates virtual gear ratios + road grade into trainer resistance, and advertises a local Direct Connect trainer (`_wahoo-fitness-tnp._tcp.local.`) for Zwift.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/architecture-en-light.svg">
    <img alt="TrainerShift Architecture" src="docs/images/architecture-en-light.svg" width="100%">
  </picture>
</p>

### Step-by-step screenshots

| Step 1 — Launch &amp; verify ANT+ | Step 2 — Pair via Wi-Fi in Zwift |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step1-en-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step1-en-light.png"><img alt="Step 1" src="docs/images/tutorial-step1-en-light.png" width="100%"></picture> | <img alt="Step 2" src="docs/images/tutorial-step2-en.svg" width="100%"> |

| Step 3 — Shift, calibrate &amp; zones | Light &amp; Dark themes |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step3-en-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step3-en-light.png"><img alt="Step 3" src="docs/images/tutorial-step3-en-light.png" width="100%"></picture> | <img alt="Dark Theme" src="docs/images/cockpit-en-dark.png" width="100%"> |

</details>

<details>
<summary><strong>Settings, automatic workout logs &amp; CLI modes</strong></summary>

- **Portable storage:** `trainershift.json` and `logs/` are saved in the same folder as `trainershift.exe`.
- **Upgrading from ZwiftANT (v0.3.0 or older):** put `trainershift.exe` in the same folder as the old `zwift-ant.exe`. Your `zwift-ant.json` settings are imported on first launch and `logs/` keeps working; then you can delete the old `.exe`.
- **Automatic logs:** every launch automatically records a session log in `logs/treino_YYYYMMDD_HHMMSS.jsonl` (toggle/split manually with `L`).
- **Live Settings (⚙️ or `,`):**
  - `min_grade_pct` / `max_grade_pct` (applied live; default `-10%` to `+16%`)
  - `preferred_ant_device_id` / `preferred_hrm_device_id` (`0` = auto; applies on restart)
  - `advertised_name` (default `"KICKR CORE 0001"`; applies on restart)
  - `global_shift` (applied live): shift gears while Zwift or MyWhoosh is in front. `]` / `[` by default, or any key you press in Settings (a page-turner or media remote works too), and RB / LB on an Xbox-compatible (XInput) gamepad. The shift keys are kept from the game only when they change gear; elsewhere they type normally. Gamepad buttons still reach the game.
  - See [`trainershift.example.json`](trainershift.example.json) for all fields.
- **Run modes:**
  ```powershell
  .\trainershift.exe            # Default: native desktop window (WebView2)
  .\trainershift.exe --tui      # Terminal interface (TUI)
  .\trainershift.exe --headless # Terminal logs + local web UI at http://127.0.0.1:7878
  ```

</details>

<details>
<summary><strong>Building from source &amp; releases (developers)</strong></summary>

Requires [Rust](https://rustup.rs/) (edition 2024, Windows MSVC target):

```powershell
# Run tests + clippy
cargo test
cargo clippy --all-targets -- -D warnings

# Refresh the README screenshots from the simulated preview (headless Chrome or Edge)
node scripts/build-pages.mjs
node scripts/capture-docs.mjs

# Standardized release package -> dist/ (trainershift.exe, portable/, .zip, SHA256SUMS.txt)
.\scripts\build-release.ps1
```

</details>

---

**License:** [GNU GPLv3](LICENSE) · Independent community project, not affiliated with Zwift, Wahoo Fitness, Garmin, or ANT+.
