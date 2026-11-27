# Contributing

Thanks for helping! There are three easy ways in, and only one needs Rust.

1. **Test it on your machine** and [file a platform report](https://github.com/SilverBoi78/osrs-local-helper/issues/new?template=platform_report.yml). Tell us your OS, GPU and model runner, and what worked or didn't.
2. **Report bugs or ideas** with the [issue templates](https://github.com/SilverBoi78/osrs-local-helper/issues/new/choose), or start a thread in [Discussions](https://github.com/SilverBoi78/osrs-local-helper/discussions).
3. **Send a pull request.** Look for issues labelled `good first issue`. Once the money-making engine lands, adding methods will be TOML only, with no Rust needed.

## Project layout

```
crates/
  osrs-data      API clients and typed models (hiscores, prices)
  osrs-store     config file, SQLite cache, cache-aware Hub
  osrs-engine    the maths: XP table, combat level, GE tax, (soon) money and DPS
  osrs-tools     tool definitions for the chat and MCP server (phase 3)
  osrs-llm       local model detection and the OpenAI-compatible client
  osrs-cli       the `osrs` command
  osrs-desktop   Tauri v2 app; the UI is in crates/osrs-desktop/ui
docs/PLAN.md     the multi-phase plan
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

On Linux, the desktop crate needs the WebKitGTK packages listed in the README.

## Working on the UI

The interface is plain HTML, CSS and JavaScript modules with no build step and no npm.

- `cargo run -p osrs-desktop` runs the real app.
- To iterate on layout faster, serve the folder (`python3 -m http.server -d crates/osrs-desktop/ui 8000`) and open it in a browser. Outside the app it uses the sample data in `ui/js/mock.js`.

Design goals: simple, calm, uncluttered. Show the few numbers that matter, put detail behind a hover or a click, and always show how old the data is. New colours go in the CSS variables at the top of `styles.css`, with a light-mode value too.

## Ground rules

- Every number shown to a player comes from a tool or engine result, and links back to its source where possible.
- "Unknown" is a valid answer. Never treat an unknown requirement as met.
- Be a good API citizen: use bulk endpoints, cache, and keep the descriptive User-Agent.
- Never touch the game client.
- Wiki-derived data is CC BY-NC-SA 3.0. Don't commit bulk wiki content into this MIT/Apache repo.

## Licence

By contributing, you agree that your contributions are dual licensed under MIT OR Apache-2.0, like the rest of the code.
