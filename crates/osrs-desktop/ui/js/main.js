import { api } from "./api.js";
import { h, icon, toast } from "./dom.js";
import { icons } from "./icons.js";
import { onboarding } from "./views/onboarding.js";
import { overview } from "./views/overview.js";
import { money } from "./views/money.js";
import { chat } from "./views/chat.js";
import { plan } from "./views/plan.js";
import { gear } from "./views/gear.js";
import { goals } from "./views/goals.js";
import { prices } from "./views/prices.js";
import { settings } from "./views/settings.js";
import { idleRunner } from "./views/ai-setup.js";

const app = document.getElementById("app");

const routes = {
  overview: { label: "Overview", icon: icons.home, view: overview },
  chat: { label: "Ask", icon: icons.chat, view: chat },
  money: { label: "Money", icon: icons.trend, view: money },
  plan: { label: "Plan", icon: icons.flag, view: plan },
  gear: { label: "Gear", icon: icons.shield, view: gear },
  goals: { label: "Goals", icon: icons.target, view: goals },
  prices: { label: "Prices", icon: icons.coins, view: prices },
  settings: { label: "Settings", icon: icons.sliders, view: settings },
};

// Shared state the views read and update.
const ctx = {
  info: null,
  player: null,
  servers: null,
  // Installed runners (Ollama, LM Studio), running or not.
  runners: null,
  // Label of the runner being started, while it starts.
  runnerStarting: null,
  // The open screen's handler for a new scan of model servers.
  onServers: null,
  lastItemId: null,
  money: null,
  chat: null,
  onPrices: null,
  pricesAt: null,
  moneyTab: "money",
  train: null,
  plan: null,
  gear: null,
  goals: [],
  navigate,
  updateSidebar,
  rescanModels,
  startRunner,
  start,
};

let main;
let navButtons = {};
let foot;

async function start() {
  ctx.info = await api.appInfo();
  if (!ctx.info.playerName) {
    app.replaceChildren(onboarding(ctx));
    return;
  }
  buildShell();
  // Goals steer the defaults on Plan, Gear and Train and earn.
  try {
    ctx.goals = await api.goalsList();
  } catch {
    ctx.goals = [];
  }
  navigate("overview");
  // Local models are opt-in: only look for them when the chat uses one.
  if (ctx.info.chatProvider === "local") {
    await rescanModels();
    autostartRunner();
  }
}

// "Start my runner when the app opens", if it isn't running already.
function autostartRunner() {
  if (!ctx.info.startRunner) return;
  const runner = idleRunner(ctx);
  if (runner) startRunner(runner).catch((err) => toast(`Couldn't start ${runner.label}: ${err}`));
}

async function startRunner(runner) {
  ctx.runnerStarting = runner.label;
  updateSidebar();
  ctx.onServers?.();
  try {
    await api.startRunner(runner.kind);
  } finally {
    ctx.runnerStarting = null;
    await rescanModels();
  }
}

function buildShell() {
  navButtons = {};
  const navItem = (key) => {
    const route = routes[key];
    const btn = h(
      "button",
      { class: "nav-item", onclick: () => navigate(key), title: route.label },
      icon(route.icon),
      h("span", {}, route.label),
    );
    navButtons[key] = btn;
    return btn;
  };
  const keys = Object.keys(routes).filter((k) => k !== "settings");
  const nav = h("nav", { class: "nav" }, keys.map(navItem));
  foot = h("div", { class: "me" });
  main = h("main", { class: "main" });
  app.replaceChildren(
    h(
      "div",
      { class: "shell" },
      h(
        "aside",
        { class: "sidebar" },
        h(
          "div",
          { class: "brand" },
          h("img", { src: "logo.svg", alt: "" }),
          h("span", {}, "OSRS Local Helper", h("small", {}, `v${ctx.info.version}`)),
        ),
        nav,
        h("div", { class: "sidebar-foot" }, navItem("settings"), foot),
      ),
      main,
    ),
  );
  updateSidebar();
}

function navigate(key) {
  // The new screen registers its own handler for live price updates.
  ctx.onPrices = null;
  ctx.onServers = null;
  for (const [k, btn] of Object.entries(navButtons)) btn.classList.toggle("active", k === key);
  main.scrollTop = 0;
  main.replaceChildren(routes[key].view(ctx));
}

function updateSidebar() {
  if (!foot) return;
  const name = ctx.player?.name ?? ctx.info.playerName;
  const { text, on, fix } = aiStatus();
  const dot = h("span", { class: `dot ${on ? "on" : ""}` });
  // When there's something to fix, the status takes you to where you fix it.
  const status = fix
    ? h("button", { class: "status", type: "button", title: "Set up the AI chat", onclick: () => navigate("settings") }, dot, h("span", {}, text))
    : h("div", { class: "status" }, dot, h("span", {}, text));
  foot.replaceChildren(
    h("div", { class: "avatar", "aria-hidden": "true" }, (name ?? "?").slice(0, 1).toUpperCase()),
    h("div", { class: "me-text" }, h("div", { class: "who" }, name), status),
  );
}

/** One line on what answers the chat, and whether it needs setting up. */
function aiStatus() {
  if (ctx.info.chatProvider !== "local") {
    if (!ctx.info.chatgptSignedIn) return { text: "Connect ChatGPT", on: false, fix: true };
    return { text: ctx.info.chatgptModel ? `ChatGPT · ${ctx.info.chatgptModel}` : "ChatGPT", on: true };
  }
  if (ctx.runnerStarting) return { text: `Starting ${ctx.runnerStarting}…`, on: false };
  if (!ctx.servers) return { text: "Looking for your model…", on: false };
  const server = ctx.servers.find((s) => s.baseUrl === ctx.info.modelEndpoint);
  if (server) return { text: ctx.info.model ? `Local · ${ctx.info.model}` : `${server.label} connected`, on: true };
  const idle = idleRunner(ctx);
  if (idle) return { text: `${idle.label} isn't running`, on: false, fix: true };
  return { text: "Local model offline", on: false, fix: true };
}

async function rescanModels() {
  const [servers, runners] = await Promise.all([api.detectModels().catch(() => []), api.findRunners().catch(() => [])]);
  ctx.servers = servers;
  ctx.runners = runners;
  updateSidebar();
  ctx.onServers?.();
  return ctx.servers;
}

// The app refreshes prices every 5 minutes in the background and tells us.
window.__TAURI__?.event.listen("prices-updated", (event) => {
  ctx.pricesAt = event.payload;
  ctx.onPrices?.();
});

start().catch((err) => {
  app.replaceChildren(
    h("div", { class: "empty" }, h("h3", {}, "Something went wrong starting up"), h("p", {}, String(err))),
  );
});
