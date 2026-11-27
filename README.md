<div align="center">

<img src="assets/logo.svg" width="88" alt="" />

# OSRS Local Helper

**A free, open-source helper for Old School RuneScape that runs on your own computer.**

It reads your public stats, live Grand Exchange prices and wiki data, works out what *your* account can actually do, and (soon) answers questions through a local AI model.

[![CI](https://github.com/SilverBoi78/osrs-local-helper/actions/workflows/ci.yml/badge.svg)](https://github.com/SilverBoi78/osrs-local-helper/actions/workflows/ci.yml)
![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)
![Status: early development](https://img.shields.io/badge/status-early%20development-orange)

</div>

<p align="center"><img src="docs/images/desktop-overview.png" width="760" alt="The desktop app's overview screen showing a player's skills" /></p>

> [!IMPORTANT]
> **We need testers.** The app is built to run on Windows, macOS and Linux, and with any GPU your local model runner supports. So far it has only been tested on one machine, so please [try it on yours and tell us how it went](#help-us-test). Bug reports and fixes are very welcome.

## What it does

| Today | Coming next |
| --- | --- |
| Your stats from the hiscores: levels, XP, combat level, boss kills, clues | Ranked money makers you can do right now, with the maths shown |
| Live GE prices: instant buy/sell, flip margin after tax, hourly volume, buy limit | Chat with a local model that calls the engine for every number |
| Works offline from a local cache, and tells you how old the data is | XP planner, gear upgrades per GP, boss readiness checks |
| Finds Ollama, LM Studio or llama.cpp running on your machine | More account types (ironman modes are out of scope for now) |

The full roadmap is in [docs/PLAN.md](docs/PLAN.md).

**How it works:** the Rust engine fetches the data, checks requirements and does the maths. The AI model only picks which tool to call and puts the result into words. It never invents a number, and every feature also works with no AI at all.

## Install

Pre-built downloads for Windows, macOS and Linux will be on the [Releases](https://github.com/SilverBoi78/osrs-local-helper/releases) page. Until the first release, build from source as shown below. It takes a few minutes.

### Build from source

1. Install [Rust](https://rustup.rs) (stable).
2. Install the system libraries Tauri needs:

   | System | Command |
   | --- | --- |
   | Arch, CachyOS, Manjaro | `sudo pacman -S --needed webkit2gtk-4.1 base-devel curl wget file openssl libappindicator-gtk3 librsvg xdotool` |
   | Debian, Ubuntu, Mint | `sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev` |
   | Fedora | `sudo dnf install webkit2gtk4.1-devel openssl-devel curl wget file libappindicator-gtk3-devel librsvg2-devel libxdo-devel` and `sudo dnf group install "c-development"` |
   | macOS | `xcode-select --install` |
   | Windows | [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) ("Desktop development with C++"). WebView2 already ships with Windows 10 and 11. |

   The [Tauri prerequisites guide](https://v2.tauri.app/start/prerequisites/) covers other systems.
3. Clone and run:

   ```sh
   git clone https://github.com/SilverBoi78/osrs-local-helper
   cd osrs-local-helper
   cargo run --release -p osrs-desktop
   ```

You don't need Node.js. The interface is plain HTML, CSS and JavaScript with no build step, so the Rust toolchain is all it takes.

To make an installer (`.deb`, `.rpm`, `.AppImage`, `.dmg`, `.msi`, `.exe`), install the Tauri CLI with `cargo install tauri-cli --locked`, then run `cargo tauri build` inside `crates/osrs-desktop`.

### Command line

There is also a CLI for power users:

```sh
cargo install --path crates/osrs-cli   # installs the `osrs` command

osrs config player "Your Name"
osrs player                 # your stats (add --activities for bosses and clues)
osrs price abyssal whip     # live GE price
osrs models                 # find local model servers
```

## Local AI models: any OS, any GPU

The helper never runs a model itself. It talks to a model **runner** over the standard OpenAI-compatible HTTP API, and the runner deals with your hardware. So the app works with whatever GPU your runner supports, or with no GPU at all.

| Runner | Default address | Hardware (see each project's docs for current support) |
| --- | --- | --- |
| [Ollama](https://ollama.com) | `http://localhost:11434/v1` | NVIDIA (CUDA), AMD (ROCm), Apple Silicon (Metal), CPU |
| [LM Studio](https://lmstudio.ai) | `http://localhost:1234/v1` | NVIDIA, AMD and Intel (Vulkan / CUDA / ROCm), Apple Silicon (Metal/MLX), CPU |
| [llama.cpp server](https://github.com/ggml-org/llama.cpp) | `http://localhost:8080/v1` | CUDA, ROCm/HIP, Vulkan, Metal, SYCL, CPU |
| Anything else OpenAI-compatible | set it in Settings | — |

The app finds all three on their default ports. No GPU? Small models run on the CPU, and every screen works without a model anyway.

## Help us test

We want the app to run well everywhere, but we can only test what we own. If you try it, **please [file a platform report](https://github.com/SilverBoi78/osrs-local-helper/issues/new?template=platform_report.yml)** even if everything worked. "It works" is useful data too. If you find a problem and know how to fix it, pull requests are very welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

| OS | Desktop | GPU | Model runner | Result |
| --- | --- | --- | --- | --- |
| CachyOS (Arch) | KDE Plasma, Wayland | AMD Radeon RX 9070 XT | LM Studio 0.4.28 (Vulkan engine), Gemma 4 E4B | ✅ App and CLI run, model detected, tool calls work |
| Windows 11 | — | any | any | ❓ needs testers |
| macOS (Apple Silicon) | — | M-series | any | ❓ needs testers |
| macOS (Intel) | — | any | any | ❓ needs testers |
| Ubuntu / Debian / Fedora | GNOME or KDE | NVIDIA, AMD, Intel | any | ❓ needs testers |
| Steam Deck (SteamOS) | Desktop mode | AMD APU | any | ❓ needs testers |

### Known issues

- **Linux: blank or white window** (often with NVIDIA drivers on Wayland). Start the app with `WEBKIT_DISABLE_DMABUF_RENDERER=1`. If that fixes it, please tell us your setup in a platform report.

## Privacy and fair use

- Everything is stored on your computer in a local SQLite file. Nothing about you is sent anywhere except the public lookups themselves: your RuneScape name to the official hiscores, and item price requests to the OSRS Wiki.
- Requests use bulk endpoints, are cached hard, and carry a User-Agent that names this project, as the [wiki's API guidelines](https://oldschool.runescape.wiki/w/RuneScape:Real-time_Prices) ask.
- The app **never touches the game client**: no memory reading, no overlays, no input automation. It only uses public web data and data you choose to share.

## Credits and licence

- Code is dual licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- Prices and game data come from the [Old School RuneScape Wiki](https://oldschool.runescape.wiki/), whose content is licensed [CC BY-NC-SA 3.0](https://creativecommons.org/licenses/by-nc-sa/3.0/). Because of that, this project is non-commercial.
- **OSRS Local Helper is not affiliated with or endorsed by Jagex Ltd.** Old School RuneScape and RuneScape are trademarks of Jagex Ltd.
