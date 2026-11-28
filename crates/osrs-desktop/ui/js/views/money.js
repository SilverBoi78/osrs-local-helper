// Money makers: what this account can do right now, best GP/hr first.
// All numbers come from the engine; this file only lays them out.

import { api } from "../api.js";
import { busy, clock, fmt, h, icon, moveBadge, rankMoves } from "../dom.js";
import { icons } from "../icons.js";
import { trainPanel } from "./train.js";

const SYNC_URL = "https://oldschool.runescape.wiki/w/RS:SYNC";
const SHOW = 12;

export function money(ctx) {
  const page = h("div", { class: "page" });
  const tabs = pageTabs(ctx);
  if (ctx.moneyTab === "train") {
    page.append(
      tabs,
      h(
        "div",
        { class: "page-head" },
        h("h1", {}, "Train and earn"),
        h("p", {}, "Everything you can make at your levels, priced live, so training doesn't cost you."),
      ),
    );
    trainPanel(ctx, page);
    return page;
  }
  const state = { lowEffort: false, showAll: false, open: null };
  const body = h("div");
  const updated = h("span");
  const refresh = h("button", { class: "btn ghost icon", title: "Refresh prices and stats" }, icon(icons.refresh));
  refresh.addEventListener("click", () => busy(refresh, () => load(true)));

  const effort = h("div", { class: "segmented" });
  const drawEffort = () =>
    effort.replaceChildren(
      ...[
        ["Any effort", false],
        ["Low effort", true],
      ].map(([label, value]) =>
        h(
          "button",
          {
            class: state.lowEffort === value ? "active" : "",
            onclick: () => {
              state.lowEffort = value;
              drawEffort();
              load(false);
            },
          },
          label,
        ),
      ),
    );
  drawEffort();

  page.append(
    tabs,
    h(
      "div",
      { class: "page-head row", style: { justifyContent: "space-between", alignItems: "flex-end" } },
      h("div", {}, h("h1", {}, "Money makers"), h("p", {}, "Ranked for your account at live Grand Exchange prices.")),
      h("div", { class: "hero-side" }, updated, refresh),
    ),
    h("div", { class: "section-bar", style: { marginTop: 0 } }, effort),
    body,
  );

  // Positions from the last draw, to show what moved when prices update.
  const ranks = new Map();
  let moves = new Map();
  const keyOf = (e) => `${e.method.id}:${e.status}`;

  if (ctx.money) draw(ctx.money);
  else body.append(h("div", { class: "skeleton", style: { height: "320px" } }));
  load(false);
  // New prices arrive every 5 minutes; re-rank in place.
  ctx.onPrices = () => load(false, true);
  return page;

  async function load(force, live = false) {
    try {
      const view = await api.moneyReport(force, state.lowEffort);
      if (!view) return;
      if (!state.lowEffort) ctx.money = view;
      const found = rankMoves(ranks, view.report.available.map(keyOf));
      moves = live ? found : new Map();
      draw(view);
    } catch (err) {
      body.replaceChildren(
        h("div", { class: "card empty" }, icon(icons.cloudOff), h("h3", {}, "Couldn't rank money makers"), h("p", {}, String(err))),
      );
    }
  }

  function draw(view) {
    const r = view.report;
    updated.replaceChildren(
      h("span", { class: "live", title: "Prices refresh every 5 minutes while the app is open" }, h("span", { class: "dot on" }), `Prices ${clock(view.pricesFetchedAt)}`),
    );
    const parts = [];

    if (!view.wikisyncSyncedAt && r.unconfirmed.length) {
      parts.push(
        h(
          "div",
          { class: "banner", style: { marginTop: 0, marginBottom: "16px" } },
          icon(icons.link),
          h(
            "span",
            { class: "grow" },
            `${r.unconfirmed.length} more methods depend on quests we can't see. Share them with the WikiSync plugin in RuneLite to check.`,
          ),
          h("button", { class: "link", onclick: () => api.openUrl(SYNC_URL) }, "How"),
        ),
      );
    }

    const shown = state.showAll ? r.available : r.available.slice(0, SHOW);
    parts.push(
      section(
        "Available now",
        shown,
        "Nothing you can confirm yet. Train a little, or turn on WikiSync so quests count.",
        (e) => e.why,
      ),
    );
    if (r.available.length > SHOW) {
      parts.push(
        h(
          "button",
          {
            class: "btn ghost",
            style: { margin: "4px auto 0", display: "flex" },
            onclick: () => {
              state.showAll = !state.showAll;
              draw(view);
            },
          },
          state.showAll ? "Show fewer" : `Show ${r.available.length - SHOW} more`,
        ),
      );
    }
    if (r.unconfirmed.length) parts.push(section("Check these first", r.unconfirmed.slice(0, 6), "", (e) => e.why));
    if (r.nearly.length) parts.push(section("Almost there", r.nearly.slice(0, 6), "", (e) => `Needs ${e.nearly}`));

    const source = view.wikiMethods
      ? `${view.curatedMethods} hand-checked methods and ${view.wikiMethods} from the wiki guides.`
      : `${view.curatedMethods} hand-checked methods. Add the wiki's full guide list in Settings.`;
    parts.push(
      h(
        "p",
        { class: "hint", style: { marginTop: "18px", textAlign: "center" } },
        source,
        r.unprofitable ? ` ${r.unprofitable} you can do are losing money today.` : "",
      ),
    );
    body.replaceChildren(...parts);
  }

  function section(title, list, empty, subtitle) {
    const card = h("div", { class: "card money-list" });
    if (!list.length) {
      card.append(h("div", { class: "empty", style: { padding: "28px" } }, h("p", {}, empty)));
    }
    list.forEach((e, i) => card.append(row(e, i, subtitle)));
    return h("section", { class: "money-section" }, h("h2", { class: "section-title" }, title), card);
  }

  function row(e, i, subtitle) {
    const id = `${e.method.id}:${e.status}`;
    const isOpen = state.open === id;
    const gp = e.profit?.gpPerHour;
    const item = h(
      "div",
      { class: `money-row ${isOpen ? "open" : ""}` },
      h(
        "button",
        {
          class: "money-main",
          onclick: () => {
            state.open = isOpen ? null : id;
            item.replaceWith(row(e, i, subtitle));
          },
        },
        h("span", { class: "money-rank num" }, i + 1),
        h(
          "span",
          { class: "grow money-text" },
          h(
            "span",
            { class: "money-name" },
            e.method.name,
            e.status === "available" && moveBadge(moves.get(keyOf(e))),
            e.method.source === "wiki" && h("span", { class: "badge neutral", title: "Imported from the wiki; requirements read automatically" }, "wiki"),
            e.warnings.length > 0 && h("span", { class: "warn-dot", title: e.warnings.join("\n") }, icon(icons.alert)),
          ),
          h("span", { class: "hint money-why" }, `${subtitle(e)} · ${capFirst(e.method.intensity)} effort`),
        ),
        h("span", { class: "money-gp num" }, gp == null ? "–" : fmt.compact(gp), h("small", {}, "/hr")),
        icon(icons.chevron, "money-chevron"),
      ),
      isOpen && details(e),
    );
    return item;
  }

  function details(e) {
    const req = (c) =>
      h(
        "li",
        { class: `req req-${c.state}` },
        icon(c.state === "met" ? icons.check : c.state === "unmet" ? icons.cross : icons.question),
        h(
          "span",
          {},
          c.label,
          c.state === "unmet" && h("span", { class: "hint" }, ` · ${c.missing}`),
          c.state === "unknown" && h("span", { class: "hint" }, ` · ${c.reason}`),
        ),
      );
    const p = e.profit;
    const m = e.method;
    return h(
      "div",
      { class: "money-details" },
      h(
        "div",
        { class: "details-grid" },
        h(
          "div",
          {},
          h("div", { class: "stat-label" }, "Requirements"),
          m.requires.length ? h("ul", { class: "reqs" }, e.requirements.map(req)) : h("p", { class: "hint" }, "None"),
          e.recommended.length > 0 && h("div", { class: "stat-label", style: { marginTop: "12px" } }, "Recommended"),
          e.recommended.length > 0 && h("ul", { class: "reqs soft" }, e.recommended.map(req)),
        ),
        p &&
          h(
            "div",
            {},
            h("div", { class: "stat-label" }, "Per hour"),
            h(
              "dl",
              { class: "sums num" },
              h("dt", {}, "Sold for"), h("dd", {}, fmt.gp(p.revenuePerHour)),
              h("dt", {}, "GE tax"), h("dd", {}, `−${fmt.gp(p.taxPerHour)}`),
              h("dt", {}, "Supplies"), h("dd", {}, `−${fmt.gp(p.costPerHour)}`),
              h("dt", { class: "total" }, "Profit"), h("dd", { class: "total" }, fmt.gp(p.gpPerHour)),
            ),
            h("p", { class: "hint" }, `${fmt.n(Math.round(m.actionsPerHour))} ${m.action} an hour`),
          ),
      ),
      e.warnings.map((w) => h("div", { class: "banner" }, icon(icons.alert), w)),
      e.missingPrices.length > 0 &&
        h("p", { class: "hint" }, `No GE price for ${e.missingPrices.join(", ")}, so they're left out.`),
      h(
        "div",
        { class: "row", style: { justifyContent: "flex-end", marginTop: "12px" } },
        h("button", { class: "btn", onclick: () => api.openUrl(m.wiki) }, "Wiki guide", icon(icons.external)),
      ),
    );
  }
}

/** "Money makers | Train and earn" switch at the top of the Money screen. */
function pageTabs(ctx) {
  const current = ctx.moneyTab ?? "money";
  return h(
    "div",
    { class: "segmented page-tabs" },
    [
      ["Money makers", "money"],
      ["Train and earn", "train"],
    ].map(([label, key]) =>
      h(
        "button",
        {
          class: current === key ? "active" : "",
          onclick: () => {
            if (current === key) return;
            ctx.moneyTab = key;
            ctx.navigate("money");
          },
        },
        label,
      ),
    ),
  );
}

/** Compact "best money right now" card for the overview. */
export function topPicks(ctx) {
  const card = h("div", { class: "card picks" }, h("div", { class: "skeleton", style: { height: "60px" } }));
  const draw = (view) => {
    const top = view?.report.available.slice(0, 3) ?? [];
    card.replaceChildren(
      h(
        "div",
        { class: "row", style: { justifyContent: "space-between", marginBottom: "6px" } },
        h("h2", { style: { margin: 0 } }, "Best money right now"),
        h("button", { class: "link", onclick: () => ctx.navigate("money") }, "See all"),
      ),
      top.length
        ? h(
            "div",
            { class: "picks-list" },
            top.map((e) =>
              h(
                "button",
                { class: "pick", onclick: () => ctx.navigate("money") },
                h("span", { class: "pick-name" }, e.method.name),
                h("span", { class: "pick-gp num" }, fmt.compact(e.profit.gpPerHour), h("small", {}, "/hr")),
              ),
            ),
          )
        : h("p", { class: "hint" }, "Nothing confirmed yet. See the Money tab for what's close."),
    );
  };
  if (ctx.money) draw(ctx.money);
  const load = () =>
    api.moneyReport(false, false).then(
      (view) => {
        ctx.money = view;
        draw(view);
      },
      () => card.remove(),
    );
  load();
  ctx.onPrices = load;
  return card;
}

const capFirst = (s) => s[0].toUpperCase() + s.slice(1);
