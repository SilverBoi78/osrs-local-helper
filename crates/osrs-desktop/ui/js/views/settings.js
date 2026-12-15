import { api } from "../api.js";
import { ago, busy, h, icon, toast } from "../dom.js";
import { icons } from "../icons.js";
import { aiSetup } from "./ai-setup.js";
import { aiCard } from "./chatgpt.js";

const REPO = "https://github.com/SilverBoi78/osrs-local-helper";

export function settings(ctx) {
  const page = h(
    "div",
    { class: "page" },
    h("div", { class: "page-head" }, h("h1", {}, "Settings")),
    h("div", { class: "settings-grid" }, account(ctx), aiCard(ctx, (opts) => localModel(ctx, opts)), memory(), storage(ctx), about(ctx)),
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
    h(
      "div",
      { class: "setting-row" },
      h("div", {}, h("div", {}, "Membership"), h("p", { class: "hint" }, "The hiscores can't tell, so money suggestions use this.")),
      membership(ctx),
    ),
  );
}

function membership(ctx) {
  const seg = h("div", { class: "segmented" });
  const draw = () =>
    seg.replaceChildren(
      ...[
        ["Member", true],
        ["Free-to-play", false],
      ].map(([label, value]) =>
        h(
          "button",
          {
            type: "button",
            class: ctx.info.members === value ? "active" : "",
            onclick: async () => {
              await api.setMembers(value);
              ctx.info.members = value;
              ctx.money = null;
              draw();
              toast(value ? "Showing members methods" : "Showing free-to-play methods");
            },
          },
          label,
        ),
      ),
    );
  draw();
  return seg;
}

/**
 * The experimental local model, folded away under the ChatGPT settings.
 * `onSwitch` redraws the ChatGPT part when the chat changes provider.
 */
function localModel(ctx, { onSwitch }) {
  const endpoint = h("input", {
    class: "input",
    id: "endpoint",
    placeholder: "http://localhost:11434/v1",
    value: ctx.info.modelEndpoint ?? "",
    spellcheck: false,
  });
  const modelSelect = h("select", { class: "select", id: "model" });
  const save = h("button", { class: "btn", type: "submit" }, "Save");

  const fillModels = () => {
    const server = ctx.servers?.find((s) => s.baseUrl === (endpoint.value || ctx.info.modelEndpoint));
    const current = ctx.info.model;
    const list = server?.models?.length ? server.models : current ? [current] : [];
    modelSelect.replaceChildren(
      h("option", { value: "" }, list.length ? "Choose a model" : "No models found"),
      ...list.map((m) => h("option", { value: m, selected: m === current }, m)),
    );
  };
  endpoint.addEventListener("change", fillModels);

  // Choosing a model here switches the chat to it.
  const switched = () => {
    ctx.info.chatProvider = "local";
    endpoint.value = ctx.info.modelEndpoint ?? "";
    fillModels();
    drawUsing();
    ctx.updateSidebar();
    onSwitch?.();
  };

  const using = h("div");
  const drawUsing = () => {
    if (ctx.info.chatProvider === "local") {
      using.replaceChildren(h("p", { class: "hint", style: { marginBottom: "12px" } }, "The chat is using your local model now."));
    } else if (ctx.info.model) {
      const tryIt = h("button", { class: "btn", type: "button" }, "Try it in the chat");
      tryIt.addEventListener("click", () =>
        busy(tryIt, async () => {
          await api.setChatProvider("local", null);
          if (!ctx.servers) await ctx.rescanModels();
          toast(`The chat uses ${ctx.info.model} now`);
          switched();
        }),
      );
      using.replaceChildren(
        h("div", { class: "setting-row", style: { marginTop: 0, marginBottom: "12px" } }, h("div", {}, h("div", {}, ctx.info.model), h("p", { class: "hint" }, "Set up and ready to try.")), tryIt),
      );
    } else {
      using.replaceChildren();
    }
  };

  const setup = h("div");
  let drawn = false;
  const drawSetup = () => {
    drawn = true;
    setup.replaceChildren(aiSetup(ctx, { onChange: switched }));
    fillModels();
  };

  const details = h(
    "details",
    { class: "experimental", open: ctx.info.chatProvider === "local" },
    h(
      "summary",
      {},
      icon(icons.chevron),
      h("span", { class: "grow" }, "Use your own model"),
      h("span", { class: "badge warn" }, "Experimental"),
    ),
    h(
      "div",
      { class: "experimental-body" },
      h(
        "p",
        { class: "hint", style: { marginBottom: "14px" } },
        "Runs on your computer through Ollama, LM Studio or llama.cpp. There's no guarantee of quality: local models can be slow and get things wrong, especially small ones.",
      ),
      using,
      setup,
      h(
        "details",
        { class: "advanced" },
        h("summary", {}, "Choose a server and model by hand"),
        h(
          "form",
          {
            onsubmit: async (e) => {
              e.preventDefault();
              await busy(save, () => api.setModel(endpoint.value, modelSelect.value || null));
              ctx.info.modelEndpoint = endpoint.value.trim().replace(/\/+$/, "") || null;
              ctx.info.model = modelSelect.value || null;
              toast("Local model saved");
              switched();
              drawSetup();
            },
          },
          h(
            "div",
            { class: "row", style: { alignItems: "flex-end" } },
            h("div", { class: "field grow", style: { marginBottom: 0 } }, h("label", { for: "endpoint" }, "Server address"), endpoint),
            h("div", { class: "field grow", style: { marginBottom: 0 } }, h("label", { for: "model" }, "Model"), modelSelect),
            save,
          ),
          h("p", { class: "hint", style: { marginTop: "10px" } }, "Any OpenAI-compatible server works."),
        ),
      ),
    ),
  );
  // Only look for runners and graphics cards once someone opens this.
  const open = () => {
    if (details.open && !drawn) drawSetup();
  };
  details.addEventListener("toggle", open);
  drawUsing();
  open();
  fillModels();
  return details;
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
    wikiGuides(ctx),
    h(
      "div",
      { class: "row", style: { marginTop: "16px", justifyContent: "space-between" } },
      h("p", { class: "hint" }, "Clearing the cache keeps your stat history."),
      clear,
    ),
  );
}

/** Notes the chat keeps about how you play, which you approve. */
function memory() {
  const list = h("div", { class: "note-list" });
  const input = h("input", { class: "input", placeholder: "e.g. I play on mobile", maxlength: 140 });
  const add = h("button", { class: "btn" }, "Add");
  const load = async () => {
    const notes = await api.notesList().catch(() => []);
    list.replaceChildren(
      ...(notes.length
        ? notes.map((n) =>
            h(
              "div",
              { class: "note-row" },
              h("span", { class: "grow" }, n.text, n.approved ? "" : h("span", { class: "badge warn" }, "waiting")),
              !n.approved && h("button", { class: "btn ghost", onclick: async () => (await api.noteApprove(n.id), load()) }, "Approve"),
              h("button", { class: "btn ghost icon", title: "Forget", onclick: async () => (await api.noteRemove(n.id), load()) }, icon(icons.cross)),
            ),
          )
        : [h("p", { class: "hint" }, "Nothing yet. The chat asks before it remembers anything.")]),
    );
  };
  add.addEventListener("click", async () => {
    await api.noteAdd(input.value);
    input.value = "";
    load();
  });
  load();
  return h(
    "div",
    { class: "card" },
    h("h2", {}, "Memory"),
    h("p", { class: "lead" }, "Short notes the chat uses, like how you like to play. Stored only on this computer."),
    list,
    h("div", { class: "row", style: { marginTop: "12px" } }, h("div", { class: "grow" }, input), add),
  );
}

function wikiGuides(ctx) {
  const status = h("p", { class: "hint" }, "Checking…");
  const update = h("button", { class: "btn", type: "button" }, "Download");
  const show = (info) => {
    status.textContent = info.count
      ? `${info.count} money-making guides${info.recipes ? ` and ${info.recipes.toLocaleString()} recipes` : ""} from the OSRS Wiki, downloaded ${ago(info.fetchedAt)}.`
      : "Add the OSRS Wiki's full list of money-making guides (about 650) to your suggestions. Recipes for Train and earn download on their own when first used.";
    update.textContent = info.count ? "Update" : "Download";
  };
  api.wikiGuidesInfo().then(show, () => (status.textContent = ""));
  update.addEventListener("click", () =>
    busy(update, async () => {
      try {
        show(await api.updateWikiGuides());
        ctx.money = null;
        ctx.train = null;
        toast("Wiki data updated");
      } catch (err) {
        toast(`Couldn't download: ${err}`);
      }
    }),
  );
  return h(
    "div",
    { class: "row", style: { justifyContent: "space-between", marginTop: "16px" } },
    h("div", { class: "grow" }, h("div", {}, "Wiki data"), status),
    update,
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
