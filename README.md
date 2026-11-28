<div align="center">

<img src="assets/logo.svg" width="88" alt="" />

# OSRS Local Helper

**A free, open-source helper for Old School RuneScape that runs on your own computer.**

It reads your public stats, live Grand Exchange prices and wiki data, works out what *your* account can actually do, and answers questions through a local AI model.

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
| **Ask in plain English**: "best money for me?", "can I do Vorkath?", "price of a shark?" A local model picks the right tool and the engine supplies every number | More bosses and skills in the curated data (contributions welcome) |
| **Train and earn**: every item you can make at your levels (about 3,800 wiki recipes), priced live, so you can train a skill without losing money. Ask "how can I make money training fletching?" | |
| **Plan**: from your level to a goal, three ways (fastest, cheapest, most AFK), switching method as better ones unlock, with hours and GP. Woodcutting, Mining, Fishing and every crafting-type skill so far | More skills in the planner (contributions welcome: [data/training](data/training/README.md)) |
| **Gear**: your DPS against any monster (melee, ranged, magic, from the wiki's damage formulas, with set effects like Obsidian, Inquisitor's, crystal armour and the twisted bow), and the best whole setup for a budget in the style you pick, with what each item adds | Special attacks; a RuneLite bank export instead of typing gear in |
| **Goals and bosses**: set goals (a level, base levels, a fire cape, Barrows gloves...) and see the next step for each, with a time estimate and a jump to Plan, Gear or the wiki guide; tick off the ones the app can't check; boss readiness (Ready / Almost / Not yet with the gap list) from each boss's wiki guide; XP gained this week; notes the chat remembers about how you play, only once you approve them | |
| **Money makers ranked for your account**: GP/hr at live prices, the requirements you meet, and what's almost unlocked | |
| Quests and diaries through [WikiSync](https://oldschool.runescape.wiki/w/RS:SYNC), so quest-locked methods count | More account types (ironman modes are out of scope for now) |
| Your stats from the hiscores: levels, XP, combat level, boss kills, clues | |
| Live GE prices: instant buy/sell, flip margin after tax, hourly volume, buy limit | |
| **Live prices**: refreshed every 5 minutes while the app is open; lists re-rank themselves and show what moved (▲ ▼), and averages cover the real last hour | |
| Works offline from a local cache, and tells you how old the data is | |
| Picks and downloads a local AI model that fits your GPU (Ollama or LM Studio) | |

The full roadmap is in [docs/PLAN.md](docs/PLAN.md).

**How it works:** the Rust engine fetches the data, checks requirements and does the maths. The AI model only picks which tool to call and puts the result into words. If an answer ever contains a number no tool returned, the app flags it under the answer. Every feature also works with no AI at all: slash commands like `/money` and `/price shark` answer straight from the engine.

## Install

One command installs the app for your user. It explains each step and asks before changing anything.

**Linux and macOS** (in a terminal):

```sh
curl -fsSL https://raw.githubusercontent.com/SilverBoi78/osrs-local-helper/main/scripts/install.sh | bash
```

**Windows** (in PowerShell):

```powershell
irm https://raw.githubusercontent.com/SilverBoi78/osrs-local-helper/main/scripts/install.ps1 | iex
```

Rather read a script before running it? Good habit. They're short and commented: [install.sh](scripts/install.sh), [install.ps1](scripts/install.ps1).

**What the installer does:**

1. Checks for the tools needed to build the app (git, a C compiler, Rust, and on Linux the WebKitGTK libraries), and offers to install anything missing.
2. Downloads the source code to `~/.osrs-local-helper/source`.
3. Builds the app. That takes 5-10 minutes the first time.
4. Installs it for your user only (no admin rights needed for this step), with a menu or Start menu entry and the `osrs` command.
5. Asks whether you want a local AI model too. See [Local AI](#local-ai-models-any-os-any-gpu).

Until version 1.0 the installer builds from source, because we don't publish ready-made downloads while the app is still being tested. After 1.0, `--prebuilt` (or `-Prebuilt` on Windows) will download a finished build instead.

**Remove it** with `bash ~/.osrs-local-helper/source/scripts/uninstall.sh`, or `uninstall.ps1` on Windows. It removes everything it added and asks before deleting your settings.

<details>
<summary>Installer options and manual build</summary>

| Option (`.sh` / `.ps1`) | What it does |
| --- | --- |
| `--dry-run` / `-DryRun` | Show every step and command; change nothing |
| `--yes` / `-Yes` | Don't ask; accept every step |
| `--with-ai` / `-WithAI`, `--no-ai` / `-NoAI` | Run or skip the AI setup without asking |
| `--ref NAME` / `-Ref NAME` | Build a branch, tag or commit other than `main` |

To pass options with the one-liner: `curl -fsSL …/install.sh | bash -s -- --dry-run`, or on Windows `& ([scriptblock]::Create((irm …/install.ps1))) -DryRun`.

**Manual build:** install [Rust](https://rustup.rs) and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system, then:

```sh
git clone https://github.com/SilverBoi78/osrs-local-helper
cd osrs-local-helper
cargo run --release -p osrs-desktop
```

You don't need Node.js. The interface is plain HTML, CSS and JavaScript with no build step. To make installers (`.deb`, `.rpm`, `.AppImage`, `.dmg`, `.msi`, `.exe`), run `cargo install tauri-cli --locked`, then `cargo tauri build` inside `crates/osrs-desktop`.

</details>

### Command line

The installer also adds `osrs`, a command line tool for power users:

```sh
osrs config player "Your Name"
osrs player                 # your stats (add --activities for bosses and clues)
osrs price abyssal whip     # live GE price
osrs money                  # money makers you can do right now
osrs train fletching        # train a skill without losing money (--xp for fastest XP, --loss 3 to allow a small loss)
osrs plan woodcutting 99    # fastest, cheapest and most AFK way to a level
osrs gear set weapon abyssal whip   # save what you wear (osrs gear to show it)
osrs dps vorkath            # DPS, max hit and accuracy with each style
osrs upgrades vorkath --budget 20m --style ranged   # best setup for the budget
osrs ready vorkath          # Ready / Almost / Not yet, with what's missing
osrs goals add 99 woodcutting
osrs progress               # XP gained in the last 7 days
osrs chat                   # ask questions; /help lists commands that skip the model
osrs chat "can I do vorkath?"
osrs ai setup               # pick and download a model that fits your computer
```

## Local AI models: any OS, any GPU

The helper never runs a model itself. It talks to a model **runner** over the standard OpenAI-compatible HTTP API, and the runner deals with your hardware. So the app works with whatever GPU your runner supports, or with no GPU at all.

**Setting it up:**

1. **A runner.** If you already use LM Studio, the helper uses it. Otherwise the installer offers to install [Ollama](https://ollama.com) (free and open source) with Ollama's official installer. You can also run `scripts/install-ai.sh` (or `install-ai.ps1`) on its own at any time.
2. **A model.** The app checks your GPU and memory and suggests a model that fits, showing the download size first. Download it in the app (Settings → Local AI model) or with `osrs ai setup`. It prefers models that passed our chat eval; the list lives in [data/models.toml](data/models.toml).

| Runner | Default address | Hardware (see each project's docs for current support) |
| --- | --- | --- |
| [Ollama](https://ollama.com) | `http://localhost:11434/v1` | NVIDIA (CUDA), AMD (ROCm, or Vulkan), Intel (Vulkan), Apple Silicon (Metal), CPU |
| [LM Studio](https://lmstudio.ai) | `http://localhost:1234/v1` | NVIDIA, AMD and Intel (Vulkan / CUDA / ROCm), Apple Silicon (Metal/MLX), CPU |
| [llama.cpp server](https://github.com/ggml-org/llama.cpp) | `http://localhost:8080/v1` | CUDA, ROCm/HIP, Vulkan, Metal, SYCL, CPU |
| Anything else OpenAI-compatible | set it in Settings | — |

No GPU? Small models run on the processor, and every screen works without a model anyway.

### Which models work well

The chat eval ([`data/eval`](data/eval/questions.toml), 77 questions) checks that a model calls the right tool with the right arguments and never states a number the tools didn't return. Results so far:

<!-- eval-results -->
| Model | Runner and GPU | Right tool | Right arguments | Made-up numbers | Median answer time |
| --- | --- | --- | --- | --- | --- |
| **Gemma 4 E4B** (recommended) | LM Studio, RX 9070 XT | 94% | 96% | 0 of 77 | 9.3 s ³ |
| Qwen3.8 27B ² | LM Studio, RX 9070 XT (doesn't fit in 16 GB, partly on the CPU) | 100% | 100% | about 2 of 52 ¹ | 20.9 s |
| Bonsai 27B ² | LM Studio, RX 9070 XT | 83% | 100% | 2 of 52 | 16.7 s |

¹ Its full run flagged 7 answers. Two were a bug in the checker (it misread minus signs), and five were the model doing its own maths or quoting game facts from memory. After a prompt fix, re-running those seven questions left 2. Correct-looking arithmetic still counts: the rule is that every number comes from the engine.

² Measured on the earlier 52-question set, before the training, planning and gear questions were added.

³ Median time rose with longer tool results (gear setups, boss checks); "can I do Vorkath?" now counts either the money-method check or boss readiness as right. As the app gains tools, the small model picks slightly worse (97% with 7 tools, 93% with 9); the misses are mostly reaching for wiki search.
<!-- /eval-results -->

Tried another model? Run `cargo run -p osrs-eval -- --model <id>` and send us the table line it prints (see [CONTRIBUTING.md](CONTRIBUTING.md#testing-a-model-with-the-chat-eval)).

## Help us test

We want the app to run well everywhere, but we can only test what we own. If you try it, **please [file a platform report](https://github.com/SilverBoi78/osrs-local-helper/issues/new?template=platform_report.yml)** even if everything worked. "It works" is useful data too. If you find a problem and know how to fix it, pull requests are very welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

| OS | Desktop | GPU | Model runner | Result |
| --- | --- | --- | --- | --- |
| CachyOS (Arch) | KDE Plasma, Wayland | AMD Radeon RX 9070 XT | LM Studio 0.4.28 (Vulkan engine), Gemma 4 E4B | ✅ App, CLI and chat work; 100% on the chat eval |
| Windows 11 | — | any | any | ❓ needs testers |
| macOS (Apple Silicon) | — | M-series | any | ❓ needs testers |
| macOS (Intel) | — | any | any | ❓ needs testers |
| Ubuntu / Debian / Fedora | GNOME or KDE | NVIDIA, AMD, Intel | any | ❓ needs testers |
| Steam Deck (SteamOS) | Desktop mode | AMD APU | any | ❓ needs testers |

### Known issues

- **Linux: blank or white window** (often with NVIDIA drivers on Wayland). Start the app with `WEBKIT_DISABLE_DMABUF_RENDERER=1`. If that fixes it, please tell us your setup in a platform report.

## Privacy and fair use

- Everything is stored on your computer in a local SQLite file. Nothing about you is sent anywhere except the public lookups themselves: your RuneScape name to the official hiscores, and item price requests to the OSRS Wiki.
- Requests use bulk endpoints, are cached hard (while the app is open, prices refresh with one small request every 5 minutes), and carry a User-Agent that names this project, as the [wiki's API guidelines](https://oldschool.runescape.wiki/w/RuneScape:Real-time_Prices) ask.
- The app **never touches the game client**: no memory reading, no overlays, no input automation. It only uses public web data and data you choose to share.

## Credits and licence

- Code is dual licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- Prices and game data come from the [Old School RuneScape Wiki](https://oldschool.runescape.wiki/), whose content is licensed [CC BY-NC-SA 3.0](https://creativecommons.org/licenses/by-nc-sa/3.0/). Because of that, this project is non-commercial.
- **OSRS Local Helper is not affiliated with or endorsed by Jagex Ltd.** Old School RuneScape and RuneScape are trademarks of Jagex Ltd.
