import { api } from "./api.js";
import { h, icon } from "./dom.js";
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
  rescanModels();
}

function buildShell() {
  navButtons = {};
  const nav = h(
    "nav",
    { class: "nav" },
    Object.entries(routes).map(([key, route]) => {
      const btn = h(
        "button",
        { class: "nav-item", onclick: () => navigate(key), title: route.label },
        icon(route.icon),
        h("span", {}, route.label),
      );
      navButtons[key] = btn;
      return btn;
    }),
  );
  foot = h("div", { class: "sidebar-foot" });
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
        foot,
      ),
      main,
    ),
  );
  updateSidebar();
}

function navigate(key) {
  // The new screen registers its own handler for live price updates.
  ctx.onPrices = null;
  for (const [k, btn] of Object.entries(navButtons)) btn.classList.toggle("active", k === key);
  main.scrollTop = 0;
  main.replaceChildren(routes[key].view(ctx));
}

function updateSidebar() {
  if (!foot) return;
  const name = ctx.player?.name ?? ctx.info.playerName;
  const server = ctx.servers?.find((s) => s.baseUrl === ctx.info.modelEndpoint) ?? null;
  let modelText = "Checking for a model…";
  let on = false;
  if (ctx.servers) {
    if (server) {
      on = true;
      modelText = ctx.info.model ? `${ctx.info.model}` : `${server.label} connected`;
    } else if (ctx.info.modelEndpoint) {
      modelText = "Model server offline";
    } else {
      modelText = ctx.servers.length ? `${ctx.servers[0].label} found` : "No AI model (optional)";
    }
  }
  foot.replaceChildren(
    h("div", { class: "who" }, name),
    h("div", { class: "status" }, h("span", { class: `dot ${on ? "on" : ""}` }), modelText),
  );
}

async function rescanModels() {
  try {
    ctx.servers = await api.detectModels();
  } catch {
    ctx.servers = [];
  }
  updateSidebar();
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
