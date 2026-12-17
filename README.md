# ZwiftANT

[Leia em Português (PT-BR)](README.pt-BR.md)

Native single-binary **Rust** bridge (Windows) that connects any **ANT+ FE-C smart trainer** (and optional ANT+ heart rate monitor) to **Zwift** on the same PC, enabling **native Zwift Virtual Shifting** over Direct Connect.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/cockpit-en-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/cockpit-en-light.png">
    <img alt="ZwiftANT Desktop UI — Virtual Shifting Cockpit" src="docs/images/cockpit-en-light.png" width="100%">
  </picture>
</p>

## How It Works

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/architecture-en-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/architecture-en-light.svg">
    <img alt="ZwiftANT Architecture — ANT+ FE-C to Zwift Direct Connect" src="docs/images/architecture-en-light.svg" width="100%">
  </picture>
</p>

1. **Smart Trainer ⇄ ZwiftANT (ANT+ FE-C via USB dongle):**
   - Reads power, cadence, and speed from any standard ANT+ FE-C smart trainer (Device Type `17`) using an **ANT USB Stick 2 / USB-m**.
   - Optionally reads an **ANT+ Heart Rate Monitor** (Channel 1) on the same USB dongle and forwards HR to Zwift.
   - Computes the equivalent grade/resistance for the active virtual gear and sends it back to the trainer via ANT+ FE-C (`Page 0x33` Track Resistance or `Page 0x30` Basic Resistance).
2. **ZwiftANT ⇄ Zwift (Local Direct Connect / mDNS):**
   - Automatically advertises a Direct Connect trainer (`KICKR CORE 0001` by default) over mDNS (`Bonjour/dnssd.dll` or `mdns-sd`) with FTMS, Cycling Power, Heart Rate, and Zwift Virtual Shifting services.
   - In Zwift, pair the trainer shown with the **Wi-Fi / Network** icon for Power, Cadence, and Controllable.
3. **Shifting:**
   - **Zwift Play / Zwift Click paired directly in Zwift (recommended):** Zwift renders the gear HUD and sends `GearRatio` updates to ZwiftANT over Direct Connect, keeping steering, braking, and menu buttons working natively.
   - **Keyboard / UI / Optional direct BLE:** Shift with `←`/`→` (`[`/`]`), on-screen controls, or pair Zwift Play/Click over BLE directly inside ZwiftANT for training apps that lack native controller support.
4. **Single Gear Ratio Factor (`0.25×` .. `4.00×`):**
   - Calibrates all 24 virtual gears to whatever fixed physical gear your bike chain is on (`0.75×` easier, `1.00×` neutral, `1.25×` harder).
   - Rider/bike weight and course grade sync automatically from Zwift (with optional manual weight override).

## Scope & Current Limitations

- **Operating System:** Windows 10 / 11 (native desktop window via WebView2, plus terminal TUI and headless web modes).
- **Trainers:** Any **ANT+ FE-C** smart trainer with a USB ANT+ stick (`0x0FCF:0x1008` / `0x1009`). Bluetooth-only trainers (without ANT+ FE-C) are not supported.
- **Simulation + Virtual Shifting only:** ERG mode (structured workout target watts) is intentionally not enabled.

## Quick Start Tutorial

### Step 1 — Download, Plug In & Launch ZwiftANT

1. Download `zwift-ant.exe` from the [Releases](https://github.com/andrelima-arch/zwift-ant/releases) page and place it in its **own folder** (for example `C:\ZwiftANT\`). ZwiftANT is **portable**: it keeps `zwift-ant.json` and `logs/` inside that folder.
2. Plug in your **ANT+ USB stick** (works with the official `libusb0` ANT+ driver or WinUSB via Zadig) and make sure **Bonjour** is installed (Zwift already installs it on Windows; `mdns-sd` acts as fallback).
3. Run `zwift-ant.exe` and pedal a couple of strokes to wake your trainer. Confirm that **ANT+ USB** and **Smart Trainer FE-C** show green status dots and that **Zwift (Wi-Fi / Network)** is ready to pair (`Pair "KICKR CORE 0001"`).
   - Want to test without getting on the bike? Flip the **Simulator** switch on.

> **Windows SmartScreen notice:** Because the release binary is unsigned, Windows Defender SmartScreen may display an "Unknown publisher" prompt on first run. Click **More info → Run anyway**, or build from source below.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step1-en-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step1-en-light.png">
    <img alt="Step 1 — Verify ANT+ USB, Smart Trainer FE-C and Direct Connect status" src="docs/images/tutorial-step1-en-light.png" width="100%">
  </picture>
</p>

### Step 2 — Pair the Network Trainer in Zwift

Open **Zwift** and go to the **Paired Devices** screen:
- Select **`KICKR CORE 0001`** with the **Wi-Fi / Network** icon (Direct Connect) for **Power Source**, **Cadence**, and **Resistance / Controllable** (and optionally **Heart Rate** if you use an ANT+ HRM).
- For **Controls**, pair your **Zwift Play / Zwift Click** directly inside Zwift over Bluetooth so steering, braking, menu buttons, and the native gear HUD all work normally.

<p align="center">
  <img alt="Step 2 — Pair KICKR CORE 0001 via Wi-Fi / Network and Zwift Play in Controls" src="docs/images/tutorial-step2-en.svg" width="100%">
</p>

### Step 3 — Shift Virtually & Calibrate Your Gear Ratio Factor

Once paired, the top badge turns green (**Virtual Shifting Active**):
1. **Shift gears (1–24):** Use **Zwift Play / Zwift Click** in-game (recommended), or `←` / `→` (`[` / `]`) keys and on-screen `−` / `+` buttons.
2. **Calibrate Gear Ratio Factor (`0.25×`–`4.00×`):** Pick a comfortable, straight-chainline physical gear on your bike, then tune the factor (`0.75×` easier, `1.00×` neutral, `1.25×` harder, or any custom value) so gear 11 feels neutral on flat roads.
3. **Check live resistance:** ZwiftANT syncs your course grade and weight automatically from Zwift and sends `Zwift Grade + Gear Offset = Trainer Target` to your FE-C trainer in real time.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/tutorial-step3-en-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/tutorial-step3-en-light.png">
    <img alt="Step 3 — Shift 24 virtual gears, calibrate Gear Ratio Factor and monitor live resistance" src="docs/images/tutorial-step3-en-light.png" width="100%">
  </picture>
</p>

### Run Modes

```powershell
# Default: native desktop window (WebView2) with EN / PT switcher
.\zwift-ant.exe

# Terminal cockpit UI (TUI)
.\zwift-ant.exe --tui

# Headless terminal + Web UI at http://127.0.0.1:7878
.\zwift-ant.exe --headless
```

### Light & Dark Themes

The desktop and web cockpit includes a built-in **Light / Dark** theme toggle and **EN / PT** language switcher:

| Light Theme | Dark Theme |
| :---: | :---: |
| ![ZwiftANT Light Theme](docs/images/cockpit-en-light.png) | ![ZwiftANT Dark Theme](docs/images/cockpit-en-dark.png) |

## Configuration (`zwift-ant.json`)

Created automatically next to `zwift-ant.exe` when you change settings (see [`zwift-ant.example.json`](zwift-ant.example.json)).

You can adjust these directly in the **Settings (⚙️)** modal in the UI (or edit `zwift-ant.json` manually):
- `min_grade_pct` / `max_grade_pct`: Trainer grade limits sent over ANT+ FE-C (defaults: `-10.0` to `16.0`, accepted range `-25.0..=0.0` and `2.0..=30.0`, with quick presets for 7% / 12% / 16% / 20% / 25% trainers). Applied **live** without restarting.
- `preferred_ant_device_id` / `preferred_hrm_device_id`: Lock to a specific ANT+ device ID (`0` = auto-detect; takes effect on restart).
- `advertised_name`: Direct Connect name advertised to Zwift (`"KICKR CORE 0001"` by default; takes effect on restart).

## Building from Source

Requires the [Rust toolchain](https://rustup.rs/) (edition 2024, MSVC target on Windows):

```powershell
# Standardized release package (tests + release build + portable folder + .zip + SHA256SUMS.txt)
.\scripts\build-release.ps1
```

Outputs are written to `dist\` (`dist\zwift-ant.exe`, `dist\portable\`, `dist\zwift-ant-v<version>-windows-x64.zip`, and `dist\SHA256SUMS.txt`). You can also run `cargo build --release` directly (`target\release\zwift-ant.exe`).

## Disclaimer

ZwiftANT is an independent open-source community project and is not affiliated with, endorsed by, or associated with Zwift, Wahoo Fitness, Garmin, or ANT+. All product names and trademarks belong to their respective owners.

## License

Licensed under the **GNU General Public License v3.0 (GPLv3)** — see [`LICENSE`](LICENSE).
