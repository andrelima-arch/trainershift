# ZwiftANT

[Leia em Português (PT-BR)](README.pt-BR.md)

Native single-binary **Rust** bridge (Windows) that connects any **ANT+ FE-C smart trainer** (and optional ANT+ heart rate monitor) to **Zwift** on the same PC, enabling **native Zwift Virtual Shifting** over Direct Connect.

## How It Works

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

## Quick Start (Pre-built Binary)

1. Download `zwift-ant.exe` from the [Releases](https://github.com/andrelima-arch/zwift-ant/releases) page.
2. Put `zwift-ant.exe` in its **own folder** (for example `C:\ZwiftANT\`). ZwiftANT is **portable**: it stores `zwift-ant.json` and `logs/` inside that folder and does not scatter files across your PC.
3. Plug in your ANT+ USB stick (works with the official `libusb0` ANT+ driver or WinUSB via Zadig).
4. Make sure **Bonjour** is installed (Zwift already installs it on Windows; `mdns-sd` is used as fallback).
5. Run `zwift-ant.exe` and pair the network trainer inside Zwift.

> **Windows SmartScreen notice:** Because the release binary is unsigned, Windows Defender SmartScreen may display an "Unknown publisher" prompt on first run. Click **More info → Run anyway**, or build from source below.

### Run Modes

```powershell
# Default: native desktop window (WebView2) with PT / EN switcher
.\zwift-ant.exe

# Terminal cockpit UI (TUI)
.\zwift-ant.exe --tui

# Headless terminal + Web UI at http://127.0.0.1:7878
.\zwift-ant.exe --headless
```

You can enable **Simulator** mode in the UI to test the full Zwift bridge without getting on the bike.

## Configuration (`zwift-ant.json`)

Created automatically next to `zwift-ant.exe` when you change settings (see [`zwift-ant.example.json`](zwift-ant.example.json)).

Key fields you can customize manually if needed:
- `min_grade_pct` / `max_grade_pct`: Trainer grade limits sent over ANT+ FE-C (defaults: `-10.0` to `16.0`, accepted range `-25.0..=0.0` and `2.0..=30.0`). Adjust to match your trainer's max incline.
- `preferred_ant_device_id` / `preferred_hrm_device_id`: Lock to a specific ANT+ device ID (`0` = auto-detect).
- `advertised_name`: Direct Connect name advertised to Zwift (`"KICKR CORE 0001"` by default).

## Building from Source

Requires the [Rust toolchain](https://rustup.rs/) (edition 2024, MSVC target on Windows):

```powershell
cargo test
cargo build --release
```

The release executable is written to `target\release\zwift-ant.exe`.

## Disclaimer

ZwiftANT is an independent open-source community project and is not affiliated with, endorsed by, or associated with Zwift, Wahoo Fitness, Garmin, or ANT+. All product names and trademarks belong to their respective owners.

## License

Licensed under the **GNU General Public License v3.0 (GPLv3)** — see [`LICENSE`](LICENSE).
