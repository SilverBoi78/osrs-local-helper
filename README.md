<div align="center">

<img src="crates/osrs-desktop/ui/logo.svg" width="88" alt="" />

# OSRS Local Helper

**A free, open-source helper for Old School RuneScape that runs on your own computer.**

It reads your public stats, live Grand Exchange prices and wiki data, works out what *your* account can actually do, and answers questions through ChatGPT.

[![CI](https://github.com/SilverBoi78/osrs-local-helper/actions/workflows/ci.yml/badge.svg)](https://github.com/SilverBoi78/osrs-local-helper/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/SilverBoi78/osrs-local-helper)](https://github.com/SilverBoi78/osrs-local-helper/releases/latest)
![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)

</div>

<p align="center"><img src="docs/images/desktop-overview.png" width="760" alt="The desktop app's overview screen showing a player's skills" /></p>

## What it does

- **Money makers for your account.** Ranked by GP/hr at live prices, using only the methods you meet the requirements for, plus what's almost unlocked.
- **Train and earn.** Everything you can make at your levels, priced live, so you can train a skill without losing money.
- **Plan.** From your level to a target three ways (fastest, cheapest, most AFK), with hours and GP.
- **Gear.** Your DPS against any monster, and the best setup for your budget in the style you pick.
- **Goals and bosses.** Set goals and see the next step for each. Boss readiness shows Ready, Almost or Not yet, with what's missing.
- **Ask in plain English.** "Best money for me?", "can I do Vorkath?". The AI picks the right tool, and every number comes from the app, not the AI.

Quests and diaries count too if you use [WikiSync](https://oldschool.runescape.wiki/w/RS:SYNC). Everything works without an AI model as well.

## Download

Get the installer for your system from the **[latest release](https://github.com/SilverBoi78/osrs-local-helper/releases/latest)**:

| System | File |
| --- | --- |
| Windows | `_x64-setup.exe` (or `.msi`) |
| macOS (Apple Silicon and Intel) | `.dmg` |
| Linux | `.AppImage`, `.deb` or `.rpm` |

The builds aren't code-signed yet, so Windows SmartScreen and macOS Gatekeeper will warn you. On Windows, choose *More info → Run anyway*. On macOS, right-click the app and choose *Open*. If it's still blocked, allow it under *System Settings → Privacy & Security*.

> [!TIP]
> **Linux: blank or white window?** This happens most often with NVIDIA on Wayland. Start the app with `WEBKIT_DISABLE_DMABUF_RENDERER=1`.

<details>
<summary>Or build it from source with one command (adds the <code>osrs</code> command line tool too)</summary>

The script explains each step and asks before changing anything. Building takes 5-10 minutes the first time.

```sh
# Linux and macOS
curl -fsSL https://raw.githubusercontent.com/SilverBoi78/osrs-local-helper/main/scripts/install.sh | bash
```

```powershell
# Windows (PowerShell)
irm https://raw.githubusercontent.com/SilverBoi78/osrs-local-helper/main/scripts/install.ps1 | iex
```

Add `--dry-run` (`-DryRun` on Windows) to see what it would do first, or read the scripts: [install.sh](scripts/install.sh), [install.ps1](scripts/install.ps1). To remove it, run `bash ~/.osrs-local-helper/source/scripts/uninstall.sh` (or `uninstall.ps1` on Windows).

A few things to try with the command line tool:

```sh
osrs config player "Your Name"
osrs money                  # money makers you can do right now
osrs plan woodcutting 99    # fastest, cheapest and most AFK way there
osrs ready vorkath          # Ready / Almost / Not yet, with what's missing
osrs chat "can I do vorkath?"
osrs --help                 # everything else
```

</details>

## AI chat (optional)

The chat uses your **ChatGPT Plus or Pro plan**: open **Settings → AI chat** and choose **Continue with ChatGPT**. Your questions and account stats are sent to OpenAI; everything else stays on your computer. The rest of the app works without it.

### Your own model (experimental)

You can also try a local model instead, with **no guarantee of quality**: local models can be slow and get things wrong, especially small ones. The app talks to a model **runner** on your computer: [Ollama](https://ollama.com), [LM Studio](https://lmstudio.ai), [llama.cpp](https://github.com/ggml-org/llama.cpp) or anything else OpenAI-compatible. The runner handles your GPU, so any GPU it supports works, and small models run without one.

Open **Settings → AI chat → Use your own model** and the app checks your hardware, suggests a model that fits and downloads it. If Ollama or LM Studio is installed but not running, the app offers to start it, and can start it every time it opens (it stops it again when you close the app). **Gemma 4 E4B** is the current pick: it's small enough for most GPUs, fast, and made up no numbers in our tests. Model results are in [CONTRIBUTING.md](CONTRIBUTING.md#testing-a-model-with-the-chat-eval).

## Help us test

So far the app has only been tested on one machine (CachyOS, AMD RX 9070 XT, LM Studio). If you try it on Windows, macOS or another Linux distribution, please **[file a platform report](https://github.com/SilverBoi78/osrs-local-helper/issues/new?template=platform_report.yml)**, even if everything worked. Bugs, fixes and new money-making methods are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md).

## Privacy and fair use

- Everything stays on your computer. The only things sent out are the public lookups themselves: your RuneScape name to the official hiscores, and price requests to the OSRS Wiki.
- Requests are cached and kept small, and they name this project in their User-Agent, as the [wiki's API guidelines](https://oldschool.runescape.wiki/w/RuneScape:Real-time_Prices) ask.
- The app **never touches the game client**: no memory reading, no overlays, no input automation.

## Credits and licence

- Code is dual licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
- Prices and game data come from the [Old School RuneScape Wiki](https://oldschool.runescape.wiki/), licensed [CC BY-NC-SA 3.0](https://creativecommons.org/licenses/by-nc-sa/3.0/), so this project is non-commercial.
- **OSRS Local Helper is not affiliated with or endorsed by Jagex Ltd.** Old School RuneScape and RuneScape are trademarks of Jagex Ltd.
