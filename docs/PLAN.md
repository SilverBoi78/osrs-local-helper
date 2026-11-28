# OSRS Local AI Helper — Multi-Phase Plan

Nov 25, 2026 · @Antulio

> **Decisions so far (Nov 27, 2026)**
> - Desktop UI: **Tauri v2** with a plain HTML/CSS/JS frontend (no Node.js or bundler), so building needs only the Rust toolchain.
> - Project and repo name: **osrs-local-helper**.
> - Account types: **normal accounts only for now**. Ironman, hardcore, ultimate and group ironman are deferred.
> - Prices API: **v2** (`prices.runescape.wiki/api/v2/osrs`). Its `/5m` and `/1h` averages are fractional, unlike v1.
> - Install: `scripts/install.sh` / `install.ps1` build from source until 1.0 (no published releases before then); `install-ai` uses LM Studio if present, otherwise Ollama; the app picks and downloads the model.
> - Status: phases 0 to 7 built; phase 4's tester criterion still open. Phases 0 to 4 built (phase 4's "done" test, three non-developer testers finishing onboarding alone, still needs testers). Onboarding: name, membership (guessed from members' skills), ironman detection from the ironman hiscore boards with a warning, WikiSync check, optional model. Phase 3: `osrs chat` and the desktop Ask screen, six tools, slash commands, and a 52-question offline eval (`osrs-eval`); Gemma 4 E4B scores 98% tool choice with no made-up numbers and is the recommended model (Qwen3.8 27B: 100% tools, about 2 answers with self-computed numbers; Bonsai 27B: 83%). Phase 2: 38 hand-checked methods in `data/money` plus an on-device import of the wiki's ~650 guides (`osrs data update`), with golden tests for a maxed, a mid-level and a fresh free-to-play account.
> - Phase 7 built: 16 curated bosses in `data/bosses` (requirements and recommended levels from each wiki strategy guide, per style), readiness verdicts with gap lists, kill counts and a DPS estimate with saved gear (golden test over the four fixture accounts); goals (level, base, boss, quest, custom) stored locally with progress, steering Plan, Gear and Train and earn defaults and marking money makers that train a goal skill, and fed to the chat; XP gained from saved snapshots (refreshed every 30 minutes while the app is open); chat memory notes the player approves. New tools: `boss_readiness`, `progress`, `remember`.
> - Phase 6, second slice: a best-setup builder for a budget in a chosen style (melee, ranged, magic), starting from worn gear, with ammo matched to bow/crossbow tier and each item's DPS share shown; set effects Obsidian (+ berserker necklace), Inquisitor's, crystal armour, twisted bow (Obsidian matches the wiki calculator's 12 test values). Fixed a hiscores bug: skills below the ranked top come back with rank -1 but a real level and XP, which the app had been discarding.
> - Phase 6 built (first slice): DPS engine for melee, ranged and magic written from the wiki's formula pages (the wiki DPS calculator is GPL-3.0, so none of its code is used; its test values are the reference: whip, Bow of faerdhinen and trident rolls and max hits at levels 1 and 99 match exactly). Potions, prayers (Piety only with King's Ransom confirmed; scroll prayers when the player says so), void, slayer helm, salve, dragonbane. Equipment and monsters from the wiki's Bucket tables, wear requirements read from item descriptions (unknown when unreadable). Upgrades ranked by DPS per million GP net of reselling. Gear screen, `osrs gear/dps/upgrades`, `dps` and `gear_upgrades` chat tools. Not yet: special attacks, set effects (Inquisitor's, Obsidian, crystal), twisted bow scaling, bow ammo tiers, a RuneLite bank import.
> - Phase 5 built: `osrs plan`, the Plan screen and the `training_plan` chat tool (it also answers "XP to level" and "what unlocks soon": separate tools made the small model pick worse, 94% vs 97%). Methods come from hand-entered wiki guide rates in `data/training` (Woodcutting, Mining, Fishing so far) plus every priced recipe for crafting-type skills; rates between listed levels are interpolated. The hand-calculation check (70→99 at a known rate, and a method switch at 75) is a unit test.
> - Pulled forward from phase 5: **Train and earn** (`osrs train`, the `training_methods` chat tool and a Money screen tab). Every wiki recipe the player can make, priced live with GP per XP, XP and GP per hour capped by buy limits and market volume. Recipes download on the player's computer, like the money guides.
> - Live prices: "last hour" averages are built from the twelve newest 5-minute blocks (the API's own hourly block can be two hours old), refreshed every 5 minutes in the background while the app is open; the lists re-rank and mark what moved.
> - Cross-platform: the app only talks HTTP to the model runner, so GPU support (CUDA, ROCm, Vulkan, Metal, CPU) comes from Ollama / LM Studio / llama.cpp. We're asking the community for platform reports.

## Overview

A free, open-source desktop app, written in Rust, that acts like a maxed-out friend for one specific Old School RuneScape account. It reads the player's public stats, live Grand Exchange prices and wiki data, works out what that player can actually do, and answers questions through a local AI model.

**Goals**

- Personal answers: "best money for my stats", "fastest XP from here", "best upgrade for 20M", "am I ready for this boss".
- Runs fully on the player's machine with a local model (Ollama, LM Studio or llama.cpp).
- Every recommendation shows its numbers and links the wiki page it came from.
- Useful even with no AI at all: every feature also works as a plain command or screen.

**Non-goals (for now)**

- Hosted models (Claude, GPT). The design leaves room for them; they come after phase 7.
- Anything that touches the game client: no memory reading, no overlays, no input automation.
- Mobile apps or a hosted web service.

## Guiding principles

1. **The engine computes, the model explains.** Rust code fetches data, checks requirements and ranks options. The model picks which tool to call and puts the result into words. It never gives a number that didn't come from a tool result.
2. **Local-first.** All data is cached on the player's machine in SQLite. Nothing about the player leaves their computer except the public lookups (hiscores, prices, wiki).
3. **"Unknown" is an answer.** If the app can't confirm a requirement (a quest with no WikiSync data, say), it shows it as unknown. It never quietly treats it as met.
4. **Be a good API citizen.** Use bulk endpoints, cache hard, send a descriptive User-Agent that includes the repo URL.
5. **Stay outside the client.** Only public web data, plus data the player chooses to share (WikiSync, a pasted bank export). This keeps it clear of Jagex's third-party software rules.
6. **Ship thin slices.** Each phase ends with something a player can use.

## Architecture

&#91;embedded content: architecture · from data sources to the apps\]

Every feature reaches the engine through `osrs-tools`, so the CLI, the desktop app, the chat and a later MCP server all get the same answers.

## Tech stack

All of it can be done in Rust. The only real choice left is the desktop UI framework (see open questions).

| Concern | Choice | Notes |
| --- | --- | --- |
| Async runtime | `tokio` | Standard choice; everything else builds on it |
| HTTP | `reqwest` (rustls) | One shared client with the project User-Agent set |
| Serialization | `serde`, `serde_json`, `toml` | API responses, config, curated data files |
| Local storage | `rusqlite` (bundled) or `sqlx` + SQLite | Cache, game-data snapshot, goals, stat history |
| Errors / logging | `thiserror`, `anyhow`, `tracing` | Typed errors in libraries, `anyhow` in binaries |
| CLI | `clap`, optional `ratatui` | The CLI is the first UI and stays as a power-user tool |
| LLM client | Thin client over `reqwest` for the OpenAI-compatible chat API | Ollama, LM Studio and llama.cpp server all speak it, so one client covers all three |
| Desktop app | Tauri v2 (web UI) or Dioxus / egui (all-Rust UI) | Decide in phase 4 |
| MCP (later) | [`rmcp`](https://docs.rs/crate/rmcp) | Official Rust MCP SDK; stdio transport |
| Testing | `wiremock`, `insta`, `proptest` | Mocked APIs, snapshot tests of ranked output, formula property tests |
| Config paths | `directories` | Correct per-OS config and cache folders |

## Data sources

Four public sources cover phases 1 to 7. Only WikiSync needs anything from the player (a RuneLite plugin they install themselves).

| Source | Endpoint | Gives us | Limits and rules | Cache for |
| --- | --- | --- | --- | --- |
| [Official hiscores](https://runescape.wiki/w/Application_programming_interface) | `secure.runescape.com/m=hiscore_oldschool/index_lite.json?player=NAME`; separate boards for ironman, hardcore and ultimate | Rank, level and XP per skill (Overall through Sailing), boss KC, clues, minigames | Unranked entries come back as `-1`. Order is fixed in the CSV form, so use the JSON form, which carries names | 10 min, plus manual refresh |
| [Real-time prices](https://oldschool.runescape.wiki/w/RuneScape:Real-time_Prices) | `prices.runescape.wiki/api/v2/osrs` with `/latest`, `/mapping`, `/5m`, `/1h`, `/timeseries` | Instant buy/sell prices, 5-minute and hourly averages with traded volume, item metadata (alch values, buy limit, members) | No hard rate limit, but never loop `id` over every item: one `/latest` call returns all of them. Descriptive User-Agent required; generic ones like `curl/x` are blocked | `/latest` and `/5m`: 5 min; `/1h`: 1 h; `/mapping`: 1 day |
| [WikiSync](https://oldschool.runescape.wiki/w/RS:SYNC) | `sync.runescape.wiki/runelite/player/...` (confirm exact path from plugin source) | Quest completion, Achievement Diary tasks, levels | Optional: only for players who run the RuneLite plugin | 1 h, plus manual refresh |
| OSRS Wiki | `oldschool.runescape.wiki/api.php` (MediaWiki API) plus Bucket structured data (for example `Bucket:Infobox_item`) | Money-making guides, training methods, equipment bonuses, monster stats, quest requirements | Content is CC BY-NC-SA 3.0: attribute it, no commercial use, share-alike. Contact the wiki team on Discord (#api-discussion) before release | Local snapshot, rebuilt weekly or after game updates |

## Workspace layout

One Cargo workspace. The engine knows nothing about the AI or the UI, so the CLI, the desktop app and a later MCP server all reuse it unchanged.

| Crate | Kind | Job | Arrives in |
| --- | --- | --- | --- |
| `osrs-data` | lib | API clients and typed models: hiscores, prices, WikiSync, wiki | Phase 1 |
| `osrs-store` | lib | SQLite cache with TTLs, game-data snapshot, stat history, goals | Phase 1 |
| `osrs-engine` | lib | Requirement checking, profit and XP math, ranking, DPS | Phases 2, 5, 6 |
| `osrs-tools` | lib | Tool definitions (name, JSON schema, handler) wrapping the engine | Phase 3 |
| `osrs-llm` | lib | Provider trait, OpenAI-compatible client, agent loop | Phase 3 |
| `osrs-cli` | bin | `osrs player`, `osrs money`, `osrs chat` | Phases 1 to 3 |
| `osrs-desktop` | bin | Desktop app | Phase 4 |
| `osrs-mcp` | bin | MCP server over the same tools | Later |
| `data/` | folder | Hand-curated TOML (money methods, boss requirements) that contributors can edit without writing Rust | Phase 2 |

# Roadmap

## Phase 0: Foundations

**Goal:** a public repo that builds, tests and lints on every OS before any features exist. Size: small.

- Create the repo with `LICENSE-MIT`, `LICENSE-APACHE`, `README`, `CONTRIBUTING`, a code of conduct, and issue templates (bug, feature, "add a money method").
- Set up the Cargo workspace with empty crates from the layout above.
- GitHub Actions: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test` on Linux, macOS and Windows.
- Shared HTTP client with one User-Agent constant, for example `osrs-helper/0.1 (+https://github.com/<you>/<repo>)`.
- Config file (TOML) in the OS config folder: player name, account type override, model endpoint, cache folder.
- README sections: "not affiliated with Jagex" and "never touches the game client".

**Done when:** CI is green on all three OSes and `osrs --version` runs.

## Phase 1: Data layer

**Goal:** fetch, parse and cache every data source, and test it against recorded responses. Size: medium.

- **Hiscores client.** Parse the JSON form into a `Player` struct (skills, activities, bosses). Detect account type by checking the ironman, hardcore and ultimate boards. Handle "player not found" and `-1` entries as unknown, not level 1.
- **Prices client.** Use `/mapping` (daily), bulk `/latest` and `/5m` (every 5 min), `/1h` for volume, and `/timeseries` only on demand for one item. Never fetch per item in a loop.
- **WikiSync client (optional).** Quests and diaries, merged into `Player` when available.
- **Wiki client.** MediaWiki API for page text, Bucket queries for structured data (items, equipment bonuses, monsters).
- **Game-data snapshot.** An `osrs data update` command that builds a local SQLite snapshot from the wiki, stamped with the date it was built.
- **Store.** One SQLite file with TTLs per source. Keep stale data usable when offline, marked with its age.
- **Tests.** Record real responses as fixtures and serve them with `wiremock`. No live network calls in CI.

**Done when:** `osrs player <name>` and `osrs price "Abyssal whip"` print correct results, and still work offline from the cache.

## Phase 2: Money-making engine (first release, CLI only)

**Goal:** `osrs money <name>` prints a ranked, explained list of money makers this player can do right now. No AI yet. Size: large. This is the core of the whole project.

- **Method data model.** Name, skill/quest/diary/item requirements, inputs and outputs per action, actions per hour, members flag, intensity (AFK / moderate / high), wiki link.
- **Seed data by hand first.** 30 to 50 well-known methods in `data/money/*.toml`, each reviewed against its wiki page. Automate importing from the wiki's money-making guide pages later in the phase, and diff the import against the hand-made set.
- **Requirement checker.** A `Requirement` enum (skill, quest, diary, combat level, item, other). Each check returns Met, Unmet (with the gap) or Unknown (with the reason).
- **Profit math,** using live buy prices for inputs and sell prices for outputs:

```latex
\text{GP/hr} = \Big(\sum \text{outputs} \cdot p_{sell} \cdot (1 - \text{tax}) - \sum \text{inputs} \cdot p_{buy}\Big) \cdot \text{actions/hr}
```

- **GE tax** goes in config, not code (currently 2% of the sale price, with a per-item cap and exemptions; check the current rules before release).
- **Liquidity check.** Flag a method when the hourly traded volume or the 4-hour buy limit can't support the quantity it needs per hour.
- **Ironman mode.** Drop methods that need the GE. Value outputs by high alch or mark them "no GE value".
- **Output.** A table with GP/hr, intensity, a "why" column, plus a "nearly unlocked" list of methods within 5 levels or one quest.

**Done when:** golden tests (`insta` snapshots) pass for three fixture accounts (a mid-level main, an ironman and a fresh account), and you've checked each ranking by hand.

## Phase 3: Local LLM chat with tool calling

**Goal:** `osrs chat` answers plain-English questions by calling engine tools through a local model. Size: medium.

- **Provider trait** (`chat`, `chat_stream`, `supports_tools`), plus one OpenAI-compatible client. Defaults to Ollama at `localhost:11434`, with LM Studio and llama.cpp server presets.
- **First tools:** `get_player`, `money_methods` (filters: AFK, members, minimum GP/hr), `price_lookup`, `item_info`, `check_requirements`, `wiki_search`. Each returns compact JSON that a small model can read.
- **Agent loop.** At most N tool calls per turn. Validate arguments against the JSON schema, give one retry with the error message, and otherwise fall back to a plain reply that says what failed.
- **Grounding rules in the system prompt:** only state numbers that came from a tool, always include the wiki link, and say "I don't know" when a tool returned Unknown.
- **Small context.** Inject a short player summary (account type, combat level, top skills, goals) rather than the full hiscores dump.
- **Slash commands** (`/money`, `/price`, `/player`) skip the model entirely. They're the fallback for weak models and for users without a GPU.
- **Eval harness.** 40 to 60 questions, each with the tool call it should produce. Run it against several 7B to 14B tool-calling models and record tool accuracy, argument accuracy, made-up numbers and speed. Recommend a default model in the README from the results.

**Done when:** the recommended model hits the target you set for tool-call accuracy (for example 90%) and produces zero made-up numbers on the eval set.

## Phase 4: Desktop app

**Goal:** a non-developer can install the app, connect a local model and get money picks in under five minutes. Size: large.

- **Pick the UI framework** first (see open questions). Whichever you choose, the backend calls the existing crates directly; no logic lives in the UI.
- **Onboarding:** enter your name, confirm the detected account type, auto-detect a running Ollama or LM Studio, and offer to pull the recommended model. Explain WikiSync and what it adds.
- **Screens:** dashboard (stats and top three picks), money table (sortable, filterable), chat (streaming, with tool results shown as cards), settings.
- **Source links:** every number links to its wiki page, and every price shows its age.
- **Packaging:** GitHub Releases with Windows, macOS and Linux builds from CI. Signed builds and auto-update can come later.

**Done when:** three testers who aren't developers each complete onboarding on their own machine without help.

## Phase 5: XP and training planner

**Goal:** "what's the best way to train X from here" gets a plan with time and cost. Size: medium.

- **Training method data:** XP/hr by level band, GP cost or profit per XP, requirements, intensity. Hand-seed the common skills first, then import from the wiki training guides.
- **Goal planner:** from current XP to a target level, three plans side by side: fastest, cheapest, most AFK. Each plan switches methods at the levels where a better one unlocks.
- **Unlock awareness:** "2 more Agility levels unlocks a better course"; "this quest gives 20k XP and unlocks a method".
- **New tools:** `training_plan`, `xp_to_level`, `nearby_unlocks`.

**Done when:** for sample goals (for example 70 to 99 in three skills), total XP and hours match a hand calculation from the wiki methods within a tolerance you set.

## Phase 6: Gear upgrades and DPS

**Goal:** "best upgrade for 20M against this monster" gets a ranked list of DPS gained per million GP. Size: large (the DPS math has many special cases).

- **Equipment and monster data** from the wiki's Bucket tables (bonuses, attack speed, slot, requirements; monster defence levels and HP).
- **DPS engine in Rust.** Start with melee against a plain monster, then add ranged, magic, prayers, potions and set effects one at a time. The wiki's own calculator is [open source on GitHub](https://github.com/weirdgloop/osrs-dps-calc): use it as the reference for expected values, and check its license before porting any code.
- **Gear input.** Hiscores don't show gear or bank. Start with manual loadout entry, then accept a pasted bank export from a RuneLite plugin the player already uses.
- **Upgrade ranking:** for each affordable item the player can wear, the DPS change divided by its net cost (buy price minus resale of the replaced item), within a budget.
- **New tools:** `dps`, `gear_upgrades`, `compare_loadouts`.

**Done when:** DPS for a set of reference loadouts matches the wiki calculator within 1%, enforced by tests.

## Phase 7: Bossing readiness, goals and memory

**Goal:** the app feels like it knows *your* account over time. Size: medium.

- **Boss readiness.** Curated `data/bosses/*.toml` with recommended stats, quests, gear tiers and unlocks per boss. The verdict is Ready, Almost or Not yet, with a gap list ("+4 Ranged, Dragon Slayer II, a better crossbow"). Boss KC from the hiscores adds context ("you've done 0 kills; here's the learner setup").
- **Goals.** "Fire cape", "base 80s", "Barrows gloves": stored locally and used to steer money, XP and gear suggestions toward the goal.
- **Progress history.** Save a hiscores snapshot on each lookup so the app can say "+1.2M XP this week" and track goal progress.
- **Chat memory.** Short local notes the player approves ("I hate Agility", "I play mobile"). They're added to the player summary and can be viewed and deleted in settings.
- **New tools:** `boss_readiness`, `goals`, `progress`.

**Done when:** "Am I ready for Vorkath?" returns a sourced gap list for each fixture account, and goals visibly change what the money and XP tools recommend.

## Later: beyond local models

None of these change the engine. They only add new ways in.

- **MCP server** (`osrs-mcp`, built on `rmcp`, stdio transport). It exposes the same tools from `osrs-tools`, so people can use them from Claude Desktop or other MCP apps with the subscription they already have.
- **Hosted providers** behind the same Provider trait (Anthropic, OpenAI and others), bring-your-own API key, stored in the OS keychain.
- **RuneLite companion plugin** (Java, separate repo, submitted through the Plugin Hub) that exports bank and gear to the app. Only if a suitable existing plugin doesn't already cover it.
- **Community data packs:** money methods, boss requirements and training methods contributed as TOML through pull requests.

# Project setup

## Open source setup

- **Code license:** dual MIT OR Apache-2.0, the Rust ecosystem default.
- **Data license is separate.** Wiki content is CC BY-NC-SA 3.0, which doesn't fit an MIT repo. Two clean options: (a) don't commit wiki-derived data; the app downloads and builds its snapshot on the player's machine at first run. (b) Keep wiki-derived data in a separate `data` repo licensed CC BY-NC-SA 3.0 with attribution. Hand-written TOML that only cites wiki pages can live in the main repo, but credit the wiki either way.
- **No selling.** The non-commercial clause means no paid tier built on wiki data. Donations to the project are a grey area; ask the wiki team.
- **API etiquette:** descriptive User-Agent with the repo URL, bulk endpoints only, caching per the data-sources table, and a heads-up in the wiki's #api-discussion Discord before the first public release.
- **Jagex:** "not affiliated with or endorsed by Jagex" in the README and the app's About screen; no Jagex logos or game art in the app's branding.
- **Contributors:** "good first issue" labels for adding money methods and boss entries (TOML only, no Rust needed), a data-validation CI job that checks every TOML file against the schema, and GitHub Discussions for ideas.

## Risks and open questions

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Small models call tools badly | Wrong or empty answers | Eval harness picks the default model; slash commands work without the model; strict schema validation with one retry |
| Wiki pages change format | Importer breaks or silently imports bad data | Hand-curated seed set, importer diffed against it in CI, snapshot stamped with its build date |
| Requirements incomplete (quests without WikiSync, items without a bank export) | Recommends things the player can't do | Unknown is shown as its own state, never treated as met; prompt the player to enable WikiSync |
| Game updates shift prices, XP rates and best gear | Advice goes stale | Short price TTLs, weekly snapshot rebuild, "data as of" shown in the UI |
| Players without a GPU | Slow or unusable chat | Slash commands and screens cover every feature; list small-model options in the README |
| API terms or endpoints change (the prices API is already on v2) | Fetchers fail | Version endpoints in config, stay in touch with the wiki team, fall back to cached data |

**Open questions**

- [x] UI framework for phase 4: **Tauri v2**, with a no-build web frontend.
- [ ] Ship a prebuilt wiki snapshot with releases, or build it on first run? Licensing points toward building it on first run.
- [ ] How to cover group ironman, hardcore and the Hardcore Worlds price feed (`/osrs-hc`). *Deferred: normal accounts only for now.*
- [x] Project name: **osrs-local-helper**. (Still open: reserve crate names on crates.io?)
