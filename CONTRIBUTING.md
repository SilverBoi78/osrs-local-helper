# Contributing

Thanks for helping! There are three easy ways in, and only one needs Rust.

1. **Test it on your machine** and [file a platform report](https://github.com/SilverBoi78/osrs-local-helper/issues/new?template=platform_report.yml). Tell us your OS, GPU and model runner, and what worked or didn't.
2. **Report bugs or ideas** with the [issue templates](https://github.com/SilverBoi78/osrs-local-helper/issues/new/choose), or start a thread in [Discussions](https://github.com/SilverBoi78/osrs-local-helper/discussions).
3. **Send a pull request.** Look for issues labelled `good first issue`. The easiest start is adding a money-making method (one TOML file in [`data/money`](data/money/README.md)) or a skill's training methods for the planner ([`data/training`](data/training/README.md)). No Rust needed. `cargo test -p osrs-engine` checks it.

## Project layout

```
crates/
  osrs-data      API clients and typed models (hiscores, prices)
  osrs-store     config file, SQLite cache, cache-aware Hub
  osrs-engine    the maths: XP table, combat level, GE tax, money-making ranking
  osrs-tools     features that combine data and engine: money report, chat tools, slash commands
  osrs-llm       model detection, the OpenAI-compatible chat client and the agent loop
  osrs-cli       the `osrs` command
  osrs-eval      scores how well a local model calls the tools (not shipped)
  osrs-desktop   Tauri v2 app; the UI is in crates/osrs-desktop/ui
data/money       hand-checked money-making methods (CC BY-NC-SA 3.0, from the wiki)
data/models.toml the local models the app recommends
data/eval        chat eval questions and the tool each should call
data/training    XP rates by level for the planner, from the wiki's training guides
data/bosses      boss requirements and recommended levels, from the wiki's strategy guides
scripts/         install, AI setup and uninstall scripts (.sh and .ps1)
```

The rule that keeps this maintainable: **the engine computes, the UI and the model only display.** No calculation belongs in JavaScript or in a prompt. Put it in a library crate where the CLI, the app and the chat all share it.

## Before you open a PR

Run the same checks CI runs:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests never touch the network. API responses are recorded in `crates/osrs-data/tests/fixtures` and served by `wiremock`.

The money engine has **golden tests** (`crates/osrs-engine/tests/golden.rs`): the full ranked report for fixture accounts at recorded prices, saved as snapshots. If your change moves a ranking, the test fails and shows the diff. Check the new ranking makes sense, then accept it with `INSTA_UPDATE=always cargo test -p osrs-engine --test golden` and commit the updated `.snap` files.

## Testing a model with the chat eval

`osrs-eval` asks a model the 79 questions in [`data/eval/questions.toml`](data/eval/questions.toml) and checks which tool it calls, with which arguments, and whether the answer contains a number no tool returned. It runs offline against fixture data (including a small hand-written recipe table in `crates/osrs-engine/tests/fixtures/recipes_bucket.json`), so only your model server is involved:

```sh
cargo run -p osrs-eval -- --model google/gemma-4-e4b          # first server found
cargo run -p osrs-eval -- --endpoint http://localhost:11434/v1 --model qwen3:8b
```

Add `--verbose` to see every answer and `--out results.json` to save them. `--show-prompt` prints the system prompt the model gets for the eval player (its whole account profile included) and needs no model. If your model scores well, add its `tested` line to [`data/models.toml`](data/models.toml) and its row to the table below. Questions a model got wrong for you make good new cases.

Results so far (79 questions; "made-up numbers" are answers with a number no tool returned):

| Model | Runner and GPU | Right tool | Right arguments | Made-up numbers | Median answer time |
| --- | --- | --- | --- | --- | --- |
| **Gemma 4 E4B** (recommended) ³ | LM Studio, RX 9070 XT | 96% | 91% | 2 of 79 | 6.9 s |
| Qwen3.5 9B ² | LM Studio, RX 9070 XT | 94% | 94% | 12 of 79 | 7.7 s |
| Qwen3.8 27B ¹ | LM Studio, RX 9070 XT (partly on the CPU) | 100% | 100% | about 2 of 52 | 20.9 s |
| Bonsai 27B ¹ | LM Studio, RX 9070 XT | 83% | 100% | 2 of 52 | 16.7 s |

¹ Measured on the earlier 52-question set, before the training, planning and gear questions were added.
² Reasons well with item data, but fills longer answers with game facts and numbers from memory (made-up numbers in 2 of 16 tricky questions with short answers, 9 of 16 with the current, more detailed answers).
³ With the full account profile in the prompt (Dec 2026): questions about the account itself can now be answered without a tool. Both "made-up" numbers were the model's own arithmetic (99 − 60 = 39 levels).

As the app gains tools, small models pick slightly worse (97% with 7 tools, 94% now); the misses are mostly reaching for wiki search. Correct-looking arithmetic by the model still counts as made up: every number must come from the engine.

On Linux, the desktop crate needs the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) (WebKitGTK and friends).

## Working on the UI

The interface is plain HTML, CSS and JavaScript modules with no build step and no npm.

- `cargo run -p osrs-desktop` runs the real app.
- To iterate on layout faster, serve the folder (`python3 -m http.server -d crates/osrs-desktop/ui 8000`) and open it in a browser. Outside the app it uses the sample data in `ui/js/mock.js`.

Design goals: simple, calm, uncluttered. Show the few numbers that matter, put detail behind a hover or a click, and always show how old the data is. New colours go in the CSS variables at the top of `styles.css`, with a light-mode value too.

## Ground rules

- Every number shown to a player comes from a tool or engine result, and links back to its source where possible. The chat checks this: numbers in an answer that no tool returned are flagged under the answer.
- "Unknown" is a valid answer. Never treat an unknown requirement as met.
- Be a good API citizen: use bulk endpoints, cache, and keep the descriptive User-Agent.
- Never touch the game client.
- Wiki-derived data is CC BY-NC-SA 3.0. Don't commit bulk wiki content into this MIT/Apache repo.

## Licence

By contributing, you agree that your contributions are dual licensed under MIT OR Apache-2.0, like the rest of the code.
