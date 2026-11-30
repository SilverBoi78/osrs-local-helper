// "Set up a local model" block, shared by the welcome screen and Settings.
// The app picks a model that fits this computer and downloads it into
// whichever runner is installed (Ollama, or LM Studio if that's what you use).
// A runner that's installed but not running gets a Start button.

import { api } from "../api.js";
import { busy, h, icon, toast } from "../dom.js";
import { icons } from "../icons.js";

const OLLAMA_DOWNLOAD = "https://ollama.com/download";

/**
 * The installed runner to offer to start, if any: the one the app is set up
 * for when it's not running, or the first installed one when nothing runs.
 */
export function idleRunner(ctx) {
  const servers = ctx.servers ?? [];
  const runners = ctx.runners ?? [];
  const up = (url) => servers.some((s) => s.baseUrl === url);
  const endpoint = ctx.info.modelEndpoint;
  const configured = runners.find((r) => r.baseUrl === endpoint);
  if (configured) return up(configured.baseUrl) ? null : configured;
  if (servers.length) return null;
  return runners[0] ?? null;
}

/** "Start LM Studio" button; resolves once it answers. */
export function startButton(ctx, runner, { primary = true, onStarted } = {}) {
  const btn = h("button", { class: `btn ${primary ? "primary" : ""}`, type: "button" }, `Start ${runner.label}`);
  btn.addEventListener("click", () =>
    busy(btn, async () => {
      try {
        await ctx.startRunner(runner);
        toast(`${runner.label} is running`);
        onStarted?.();
      } catch (err) {
        toast(`Couldn't start ${runner.label}: ${err}`);
      }
    }),
  );
  return btn;
}

export function aiSetup(ctx, { onChange } = {}) {
  const root = h("div", { class: "ai-setup" }, h("div", { class: "skeleton", style: { height: "92px" } }));
  let rec = null;
  let showAll = false;
  let downloading = null; // { id, completed, total, status }

  ctx.onServers = () => {
    if (root.isConnected && !downloading) draw(ctx.servers ?? []);
  };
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

  // "Start LM Studio when the app opens", for a runner we can start.
  function autostartToggle(runner) {
    const box = h("input", { type: "checkbox", checked: !!ctx.info.startRunner });
    box.addEventListener("change", async () => {
      await api.setStartRunner(box.checked);
      ctx.info.startRunner = box.checked;
    });
    return h("label", { class: "check" }, box, ` Start ${runner.label} when the app opens`);
  }

  function draw(servers) {
    if (ctx.runnerStarting) {
      root.replaceChildren(
        h(
          "div",
          { class: "notice" },
          icon(icons.cpu),
          h(
            "div",
            { class: "grow" },
            h("div", { class: "notice-title" }, `Starting ${ctx.runnerStarting}…`),
            h("p", {}, "This can take a few seconds the first time."),
          ),
        ),
      );
      return;
    }

    const idle = idleRunner(ctx);
    if (idle) {
      root.replaceChildren(
        h(
          "div",
          { class: "notice" },
          icon(icons.cpu),
          h(
            "div",
            { class: "grow" },
            h("div", { class: "notice-title" }, `${idle.label} isn't running`),
            h("p", {}, "It's installed. Start it and the app connects by itself."),
          ),
        ),
        h(
          "div",
          { class: "row", style: { justifyContent: "space-between", alignItems: "center", marginTop: "12px" } },
          autostartToggle(idle),
          startButton(ctx, idle),
        ),
      );
      return;
    }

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
      startable(server),
    );
  }

  // The autostart toggle, when the connected server is a runner we can start.
  function startable(server) {
    const runner = ctx.runners?.find((r) => r.baseUrl === server.baseUrl);
    return runner ? h("div", { style: { marginTop: "12px" } }, autostartToggle(runner)) : null;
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
