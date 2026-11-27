// "Set up a local model" block, shared by the welcome screen and Settings.
// The app picks a model that fits this computer and downloads it into
// whichever runner is installed (Ollama, or LM Studio if that's what you use).

import { api } from "../api.js";
import { busy, h, icon, toast } from "../dom.js";
import { icons } from "../icons.js";

const OLLAMA_DOWNLOAD = "https://ollama.com/download";

export function aiSetup(ctx, { onChange } = {}) {
  const root = h("div", { class: "ai-setup" }, h("div", { class: "skeleton", style: { height: "92px" } }));
  let rec = null;
  let showAll = false;
  let downloading = null; // { id, completed, total, status }

  load();
  return root;

  async function load() {
    const [servers, recommendation] = await Promise.all([
      ctx.servers ? Promise.resolve(ctx.servers) : ctx.rescanModels(),
      rec ? Promise.resolve(rec) : api.aiRecommendation().catch(() => null),
    ]);
    rec = recommendation;
    draw(servers);
  }

  function target(servers) {
    return servers.find((s) => s.baseUrl === ctx.info.modelEndpoint) ?? servers[0] ?? null;
  }

  function draw(servers) {
    const server = target(servers);
    if (!server) {
      const scan = h("button", { class: "btn", type: "button" }, icon(icons.refresh), "Scan again");
      scan.addEventListener("click", () => busy(scan, async () => draw(await ctx.rescanModels())));
      root.replaceChildren(
        h(
          "div",
          { class: "notice" },
          icon(icons.cpu),
          h(
            "div",
            { class: "grow" },
            h("div", { class: "notice-title" }, "No AI runner found"),
            h(
              "p",
              {},
              "Install Ollama (free) to chat with your stats, or start LM Studio's server if you already use it. Everything else works without one.",
            ),
          ),
        ),
        h(
          "div",
          { class: "row", style: { justifyContent: "flex-end", marginTop: "12px" } },
          scan,
          h("button", { class: "btn primary", type: "button", onclick: () => api.openUrl(OLLAMA_DOWNLOAD) }, "Get Ollama", icon(icons.external)),
        ),
      );
      return;
    }

    if (!rec) {
      root.replaceChildren(h("p", { class: "hint" }, `Connected to ${server.label}.`));
      return;
    }

    const models = showAll ? [...rec.alternatives].reverse() : [rec.model];
    root.replaceChildren(
      h("p", { class: "hint", style: { marginBottom: "10px" } }, `${rec.hardware.summary} · using ${server.label}`),
      ...models.map((m) => modelRow(m, server)),
      h(
        "button",
        {
          class: "link",
          type: "button",
          style: { marginTop: "8px", fontSize: "13px" },
          onclick: () => {
            showAll = !showAll;
            draw(servers);
          },
        },
        showAll ? "Show only the recommended model" : "Other sizes",
      ),
    );
  }

  function modelRow(m, server) {
    const id = server.kind === "lm-studio" ? m.lmstudio : m.ollama;
    const installed = server.models.includes(id);
    const inUse = installed && ctx.info.model === id && ctx.info.modelEndpoint === server.baseUrl;
    const recommended = m.ollama === rec.model.ollama;

    let action;
    if (downloading?.id === id) {
      const pct = downloading.total ? Math.floor((downloading.completed / downloading.total) * 100) : 0;
      const gb = (b) => (b / 1024 ** 3).toFixed(1);
      action = h(
        "div",
        { class: "download" },
        h("div", { class: "progress" }, h("span", { style: { width: `${pct}%` } })),
        h(
          "div",
          { class: "hint num" },
          downloading.total ? `${downloading.status} · ${gb(downloading.completed)} of ${gb(downloading.total)} GB` : downloading.status,
        ),
      );
    } else if (inUse) {
      action = h("span", { class: "badge" }, "In use");
    } else if (installed) {
      action = h("button", { class: "btn", type: "button", onclick: () => use(server, id, m) }, "Use");
    } else {
      action = h(
        "button",
        { class: `btn ${recommended ? "primary" : ""}`, type: "button", disabled: !!downloading, onclick: () => download(server, id, m) },
        "Download",
      );
    }

    return h(
      "div",
      { class: `model-row ${recommended ? "recommended" : ""}` },
      h(
        "div",
        { class: "grow" },
        h("div", { class: "model-name" }, m.name, recommended && h("span", { class: "badge" }, "Best fit")),
        h("div", { class: "hint" }, `About ${m.downloadGb} GB · ${m.note}`),
      ),
      action,
    );
  }

  async function use(server, id, m) {
    await api.setModel(server.baseUrl, id);
    ctx.info.modelEndpoint = server.baseUrl;
    ctx.info.model = id;
    ctx.updateSidebar();
    toast(`Using ${m.name}`);
    draw(ctx.servers);
    onChange?.();
  }

  async function download(server, id, m) {
    downloading = { id, completed: 0, total: 0, status: "Starting" };
    draw(ctx.servers);
    try {
      await api.downloadModel(server.baseUrl, server.kind, id, (p) => {
        downloading = { id, ...p };
        draw(ctx.servers);
      });
      ctx.info.modelEndpoint = server.baseUrl;
      ctx.info.model = id;
      downloading = null;
      await ctx.rescanModels();
      toast(`${m.name} is ready`);
      onChange?.();
    } catch (err) {
      downloading = null;
      toast(`Download failed: ${err}`);
    }
    draw(ctx.servers);
  }
}
