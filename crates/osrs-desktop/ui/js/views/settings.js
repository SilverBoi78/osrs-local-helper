import { api } from "../api.js";
import { busy, h, icon, toast } from "../dom.js";
import { icons } from "../icons.js";

const REPO = "https://github.com/SilverBoi78/osrs-local-helper";

export function settings(ctx) {
  const page = h(
    "div",
    { class: "page" },
    h("div", { class: "page-head" }, h("h1", {}, "Settings")),
    h("div", { class: "settings-grid" }, account(ctx), model(ctx), storage(ctx), about(ctx)),
  );
  return page;
}

function account(ctx) {
  const input = h("input", {
    class: "input grow",
    value: ctx.player?.name ?? ctx.info.playerName ?? "",
    maxlength: 12,
    spellcheck: false,
  });
  const error = h("p", { class: "error-text" });
  const save = h("button", { class: "btn primary", type: "submit" }, "Save");
  return h(
    "form",
    {
      class: "card",
      onsubmit: async (e) => {
        e.preventDefault();
        error.textContent = "";
        try {
          ctx.player = await busy(save, () => api.setPlayer(input.value));
          ctx.info.playerName = ctx.player.name;
          input.value = ctx.player.name;
          ctx.updateSidebar();
          toast(`Now following ${ctx.player.name}`);
        } catch (err) {
          error.textContent = String(err);
        }
      },
    },
    h("h2", {}, "Account"),
    h("p", { class: "lead" }, "The RuneScape name this helper is set up for."),
    h("div", { class: "row" }, input, save),
    error,
  );
}

function model(ctx) {
  const endpoint = h("input", {
    class: "input",
    id: "endpoint",
    placeholder: "http://localhost:11434/v1",
    value: ctx.info.modelEndpoint ?? "",
    spellcheck: false,
  });
  const modelSelect = h("select", { class: "select", id: "model" });
  const found = h("div");
  const scan = h("button", { class: "btn", type: "button" }, icon(icons.refresh), "Scan again");
  const save = h("button", { class: "btn primary", type: "submit" }, "Save");

  const fillModels = (models) => {
    const current = ctx.info.model;
    const list = models.length ? models : current ? [current] : [];
    modelSelect.replaceChildren(
      h("option", { value: "" }, list.length ? "Choose a model" : "No models found"),
      ...list.map((m) => h("option", { value: m, selected: m === current }, m)),
    );
  };

  const drawServers = (servers) => {
    if (!servers.length) {
      found.replaceChildren(
        h(
          "div",
          { class: "server" },
          h("span", { class: "dot" }),
          h("div", { class: "grow" }, h("div", {}, "No model server running"), h("div", { class: "hint" }, "Start Ollama, LM Studio or llama.cpp, then scan again.")),
        ),
      );
      fillModels([]);
      return;
    }
    found.replaceChildren(
      ...servers.map((s) => {
        const use = h("button", { class: "btn", type: "button" }, "Use");
        use.addEventListener("click", () => {
          endpoint.value = s.baseUrl;
          fillModels(s.models);
        });
        return h(
          "div",
          { class: "server" },
          h("span", { class: "dot on" }),
          h(
            "div",
            { class: "grow" },
            h("div", {}, s.label),
            h("div", { class: "hint" }, `${s.baseUrl} · ${s.models.length} model${s.models.length === 1 ? "" : "s"}`),
          ),
          use,
        );
      }),
    );
    const match = servers.find((s) => s.baseUrl === (endpoint.value || ctx.info.modelEndpoint)) ?? servers[0];
    if (!endpoint.value) endpoint.value = match.baseUrl;
    fillModels(match.models);
  };

  scan.addEventListener("click", () => busy(scan, async () => drawServers(await ctx.rescanModels())));
  if (ctx.servers) drawServers(ctx.servers);
  else {
    found.append(h("div", { class: "skeleton", style: { height: "58px", marginBottom: "14px" } }));
    ctx.rescanModels().then(drawServers);
  }

  return h(
    "form",
    {
      class: "card",
      onsubmit: async (e) => {
        e.preventDefault();
        await busy(save, () => api.setModel(endpoint.value, modelSelect.value || null));
        ctx.info.modelEndpoint = endpoint.value.trim().replace(/\/+$/, "") || null;
        ctx.info.model = modelSelect.value || null;
        ctx.updateSidebar();
        toast("Model settings saved");
      },
    },
    h("h2", {}, "Local AI model"),
    h(
      "p",
      { class: "lead" },
      "Optional. Runs on your own computer through Ollama, LM Studio or llama.cpp — on any GPU they support, or on the CPU.",
    ),
    found,
    h(
      "div",
      { class: "row", style: { alignItems: "flex-end" } },
      h("div", { class: "field grow", style: { marginBottom: 0 } }, h("label", { for: "endpoint" }, "Server address"), endpoint),
      h("div", { class: "field grow", style: { marginBottom: 0 } }, h("label", { for: "model" }, "Model"), modelSelect),
    ),
    h(
      "div",
      { class: "row", style: { marginTop: "16px", justifyContent: "space-between" } },
      h("p", { class: "hint" }, "Chat is coming in the next update; your choice is saved for it."),
      h("div", { class: "row" }, scan, save),
    ),
  );
}

function storage(ctx) {
  const clear = h("button", { class: "btn danger" }, "Clear cache");
  clear.addEventListener("click", () =>
    busy(clear, async () => {
      await api.clearCache();
      ctx.player = null;
      toast("Cache cleared");
    }),
  );
  return h(
    "div",
    { class: "card" },
    h("h2", {}, "Data on this computer"),
    h("p", { class: "lead" }, "Prices and stats are cached here so the app stays quick and works offline."),
    h("div", { class: "path selectable" }, ctx.info.dataDir),
    h(
      "div",
      { class: "row", style: { marginTop: "16px", justifyContent: "space-between" } },
      h("p", { class: "hint" }, "Clearing the cache keeps your stat history."),
      clear,
    ),
  );
}

function about(ctx) {
  const link = (text, url) => h("button", { class: "link", type: "button", onclick: () => api.openUrl(url) }, text);
  return h(
    "div",
    { class: "card" },
    h("h2", {}, "About"),
    h(
      "div",
      { class: "about-list", style: { marginTop: "12px" } },
      h("p", {}, `OSRS Local Helper ${ctx.info.version} — free and open source (MIT or Apache-2.0).`),
      h("p", {}, "Not affiliated with or endorsed by Jagex Ltd. It never reads or touches the game client."),
      h(
        "p",
        {},
        "Prices and game data come from the ",
        link("OSRS Wiki", "https://oldschool.runescape.wiki/"),
        " (CC BY-NC-SA 3.0).",
      ),
      h(
        "p",
        {},
        link("Source code", REPO),
        " · ",
        link("Report a problem", `${REPO}/issues/new/choose`),
        " · ",
        link("Help test on your system", `${REPO}#help-us-test`),
      ),
    ),
  );
}
