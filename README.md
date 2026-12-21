# ZwiftANT

[Ler em Português (PT-BR)](README.pt-BR.md) · [Download `zwift-ant.exe`](https://github.com/andrelima-arch/zwift-ant/releases/latest) · [Simulator Preview](https://andrelima-arch.github.io/zwift-ant/demo/)

Use **Zwift's 24 native virtual gears** on any **ANT+ FE-C smart trainer** on Windows — single portable executable, 100% local, no installer.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/cockpit-en-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/cockpit-en-light.png">
    <img alt="ZwiftANT Desktop Cockpit" src="docs/images/cockpit-en-light.png" width="100%">
  </picture>
</p>

## What You Need

- **Windows 10 / 11 (64-bit)** running Zwift on the same PC
- **ANT+ USB dongle** (`USB Stick 2` or `USB-m`, works with official `libusb0` or WinUSB/Zadig)
- **Any ANT+ FE-C smart trainer** (+ optional ANT+ Heart Rate Monitor)
- **Zwift Play / Zwift Click** (optional — you can also shift with the keyboard, a remote, a gamepad or on-screen buttons)

> **Scope:** Simulation + 24 Virtual Gears for ANT+ FE-C trainers. ERG mode (structured watts) and Bluetooth-only trainers are not supported.

## Quick Start (3 Steps)

1. **Download & launch:** put [`zwift-ant.exe`](https://github.com/andrelima-arch/zwift-ant/releases/latest) in its own folder (e.g. `C:\ZwiftANT\`), plug in your ANT+ USB dongle, double-click `zwift-ant.exe`, and spin the pedals until **ANT+ USB** and **Smart Trainer FE-C** turn green.
   - *Windows SmartScreen notice:* unsigned open-source binary — click **More info → Run anyway** (or verify `SHA256SUMS.txt`).
2. **Pair in Zwift:** open **Paired Devices** and select **`KICKR CORE 0001`** with the **Wi-Fi / Network** icon for **Power**, **Cadence**, and **Controllable** (and optionally **Heart Rate**). Pair **Zwift Play / Click** directly inside Zwift **Controls**.
3. **Ride & shift:** shift gears `1–24` with Zwift Play / Click (or `←` / `→`). Leave your bike chain in one quiet gear and adjust **Gear Ratio Factor** (`0.25×`–`4.00×`) so gear `11` feels neutral on flat roads.

---

### Optional Windows HUD

Enable **Map**, **Elevation** and **Climb** independently under **Settings → Route · HUD**. Expand each panel’s options to select fields, size, opacity and map zoom. Click **Show HUD** and drag each unlocked window. Preferences are saved automatically. To try a previous ride, select **Replay** and an archived log with checkpoints. Replay runs at 10× in the route panels only. Switch back to **Live** for your ride.

The panels read Zwift's own log: `%LOCALAPPDATA%/Zwift/logs` on current builds, or `Documents/Zwift/Logs` on older ones (the most recently written wins), plus nine archived logs for replay. For a custom location, set `ZWIFTANT_ZWIFT_DIR` to the folder containing `Logs`. The route is recognised when you pick it in Zwift (by its route hash), so the panels show it during the lead-in; checkpoint 1 is the start line and laps are counted. Between checkpoints, live position follows a power model calibrated on the real checkpoint spacing. Turns, stops and drafting can still affect accuracy. A known route stays on screen when you stop; it clears when the ride ends. If you switch routes mid-ride, join another rider or the route is switched off (a U-turn, for example), the panels follow straight away, show "Heading to the route" instead of a lead-in, and switch to any route whose checkpoints start arriving. Joining a pace partner (or any rider) on another route shows the new route and your position on it straight away, from the checkpoint Zwift logs for the drop-in. Grade and ascent use offline [zwift-data 2.2.1](https://github.com/andipaetzold/zwift-data) profiles (MIT), including named KOMs such as Alpe du Zwift. Outside a climb, the Climb panel previews the next 500 m and suggests the virtual gear that holds your target cadence (default 90 rpm, adjustable) at your current power. Other climbs require at least 250 m, 10 m elevation gain and 2% average grade. Routes without a profile still show distance and total ascent from Zwift's log. No screen capture or trainer commands are involved.

Click **Show HUD** on the telemetry card. Drag anywhere on the bar or compact panel to move it. Choose the layout, metrics and opacity in **Settings → HUD**. Enable **Lock position** to pass clicks through to the game. Disable it to move the HUD again.

The HUD stays visible when you minimize ZwiftANT. **Hide HUD** closes the overlay and its read-only connection. Showing it again during the same session restores its last position.

If exclusive fullscreen covers the HUD, use windowed or borderless mode. Metrics from sensors paired directly with MyWhoosh may be unavailable to ZwiftANT.

## More Details

<details>
<summary><strong>Visual setup guide, architecture &amp; themes</strong></summary>

### Architecture

ZwiftANT reads your ANT+ FE-C trainer (and optional ANT+ HRM on Channel 1) over USB, translates virtual gear ratios + road grade into trainer resistance, and advertises a local Direct Connect trainer (`_wahoo-fitness-tnp._tcp.local.`) for Zwift.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/architecture-en-light.svg">
    <img alt="ZwiftANT Architecture" src="docs/images/architecture-en-light.svg" width="100%">
  </picture>
</p>

### Step-by-step screenshots

| Step 1 — Launch &amp; verify ANT+ | Step 2 — Pair via Wi-Fi in Zwift |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step1-en-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step1-en-light.png"><img alt="Step 1" src="docs/images/tutorial-step1-en-light.png" width="100%"></picture> | <img alt="Step 2" src="docs/images/tutorial-step2-en.svg" width="100%"> |

| Step 3 — Shift &amp; calibrate | Light &amp; Dark themes |
| :---: | :---: |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step3-en-dark.png"><source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step3-en-light.png"><img alt="Step 3" src="docs/images/tutorial-step3-en-light.png" width="100%"></picture> | <img alt="Dark Theme" src="docs/images/cockpit-en-dark.png" width="100%"> |

</details>

<details>
<summary><strong>Settings, automatic workout logs &amp; CLI modes</strong></summary>

- **Portable storage:** `zwift-ant.json` and `logs/` are saved in the same folder as `zwift-ant.exe`.
- **Training zones (Settings):** enter your FTP and max heart rate to colour power (Zwift's six zones, from a 3 s average so it does not flicker) and heart rate (five zones) on the HUD and the cockpit, with a Z1–Z6 badge. 0 turns it off. If the Zwift log has your FTP, Settings offers to use it.
- **Signal health (Logs tab):** ANT+ packet loss and received rate for the trainer and heart-rate strap over the last 30 s, how long the trainer takes to confirm commands (and gear or grade changes), and how often the power filters stepped in (isolated 0 W held, power recovered from accumulated energy, frozen buffer zeroed). The Devices card shows the same quality as a badge.
- **Automatic logs:** every launch automatically records a session log in `logs/treino_YYYYMMDD_HHMMSS.jsonl` (toggle/split manually with `L`).
- **Live Settings (⚙️ or `,`):**
  - `min_grade_pct` / `max_grade_pct` (applied live; default `-10%` to `+16%`)
  - `preferred_ant_device_id` / `preferred_hrm_device_id` (`0` = auto; applies on restart)
  - `advertised_name` (default `"KICKR CORE 0001"`; applies on restart)
  - `global_shift` (applied live): shift gears while Zwift or MyWhoosh is in front. `]` / `[` by default, or any key you press in Settings (a page-turner or media remote works too), and RB / LB on an Xbox-compatible (XInput) gamepad. The shift keys are kept from the game only when they change gear; elsewhere they type normally. Gamepad buttons still reach the game.
  - See [`zwift-ant.example.json`](zwift-ant.example.json) for all fields.
- **Run modes:**
  ```powershell
  .\zwift-ant.exe            # Default: native desktop window (WebView2)
  .\zwift-ant.exe --tui      # Terminal interface (TUI)
  .\zwift-ant.exe --headless # Terminal logs + local web UI at http://127.0.0.1:7878
  ```

</details>

<details>
<summary><strong>Building from source &amp; releases (developers)</strong></summary>

Requires [Rust](https://rustup.rs/) (edition 2024, Windows MSVC target):

```powershell
# Run tests + clippy
cargo test
cargo clippy --all-targets -- -D warnings

# Standardized release package -> dist/ (zwift-ant.exe, portable/, .zip, SHA256SUMS.txt)
.\scripts\build-release.ps1
```

</details>

---

**License:** [GNU GPLv3](LICENSE) · Independent community project, not affiliated with Zwift, Wahoo Fitness, Garmin, or ANT+.
