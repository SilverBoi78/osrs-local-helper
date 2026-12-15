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
  const state = { lowEffort: false, showAll: false, open: null, category: "" };
  let lastView = null;
  const category = h(
    "select",
    { class: "select train-skill", "aria-label": "Type of method" },
    h("option", { value: "" }, "All types"),
    ["Combat", "Skilling", "Processing", "Collecting"].map((c) => h("option", { value: c }, c)),
  );
  category.addEventListener("change", () => {
    state.category = category.value;
    state.open = null;
    if (lastView) draw(lastView);
  });
  // Only the chosen type, everywhere in the report.
  const only = (list) => (state.category ? list.filter((e) => e.method.category === state.category) : list);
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
    h("div", { class: "section-bar train-bar", style: { marginTop: 0 } }, category, effort),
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
    lastView = view;
    const r = {
      ...view.report,
      available: only(view.report.available),
      unconfirmed: only(view.report.unconfirmed),
      nearly: only(view.report.nearly),
    };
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
            lastView?.goalMethods?.[e.method.id] && h("span", { class: "badge warn", title: "Trains a skill in your goals" }, `Goal: ${lastView.goalMethods[e.method.id]}`),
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
    const perHour = fmt.n(Math.round(p?.actionsPerHour ?? m.actionsPerHour));
    return h(
      "div",
      { class: "money-details" },
      m.how && h("p", { class: "how" }, m.how),
      h(
        "div",
        { class: "details-grid" },
        h(
          "div",
          {},
          h("div", { class: "stat-label" }, `Each time · one of ${perHour} ${m.action} an hour`),
          eachTime(e),
        ),
        p &&
          h(
            "div",
            {},
            h("div", { class: "stat-label" }, "Over an hour"),
            h(
              "dl",
              { class: "sums num" },
              h("dt", {}, `${perHour} ${m.action} × ${profitEach(e)} each`), h("dd", {}, ""),
              h("dt", { class: "total" }, "Profit"), h("dd", { class: `total ${p.gpPerHour >= 0 ? "good" : "bad"}` }, fmt.signedGp(p.gpPerHour)),
            ),
            p.limitedBy &&
              h(
                "p",
                { class: "hint" },
                `Fewer than the guide's ${fmt.n(Math.round(m.actionsPerHour))} an hour: limited by the ${p.limitedBy === "market" ? "market (only so many sell each hour)" : "GE buy limit"}.`,
              ),
            p.costPerHour > 0 &&
              h(
                "p",
                { class: "hint" },
                `Cash to start: about ${fmt.compact(p.costPerHour)} buys an hour of supplies. You can buy in smaller batches and resell as you go.`,
              ),
          ),
      ),
      (m.requires.length > 0 || e.recommended.length > 0) &&
        h(
          "div",
          { class: "details-reqs" },
          h("div", { class: "stat-label" }, "Requirements"),
          h("ul", { class: "reqs inline" }, e.requirements.map(req)),
          e.recommended.length > 0 && h("ul", { class: "reqs inline soft" }, e.recommended.map(req)),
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
  const section = h("section", { class: "section picks" }, h("div", { class: "skeleton", style: { height: "92px" } }));
  const draw = (view) => {
    const top = view?.report.available.slice(0, 3) ?? [];
    section.replaceChildren(
      h(
        "div",
        { class: "section-head" },
        h("h2", {}, "Best money right now"),
        h("button", { class: "link with-icon", onclick: () => ctx.navigate("money") }, "See all", icon(icons.chevron)),
      ),
      top.length
        ? h(
            "div",
            { class: "picks-list" },
            top.map((e, i) =>
              h(
                "button",
                { class: "pick", onclick: () => ctx.navigate("money") },
                h("span", { class: "pick-rank" }, i + 1),
                h("span", { class: "pick-name" }, e.method.name),
                h("span", { class: "pick-gp num" }, fmt.compact(e.profit.gpPerHour), h("small", {}, " gp/hr")),
                e.why && h("span", { class: "pick-why" }, capFirst(e.why)),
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
      () => section.remove(),
    );
  load();
  ctx.onPrices = load;
  return section;
}

const capFirst = (s) => s[0].toUpperCase() + s.slice(1);

/** "1", "4", "1 per 26": how many of something per action. */
function howMany(q) {
  if (q >= 1) return Number.isInteger(q) ? String(q) : q.toFixed(1).replace(/\.0$/, "");
  if (q <= 0) return "0";
  return `1 per ${Math.round(1 / q)}`;
}

function profitEach(e) {
  const v = (e.each ?? []).reduce((sum, l) => sum + l.total, 0);
  return `${v >= 0 ? "+" : "−"}${fmt.n(Math.abs(Math.round(v)))}`;
}

/** The item-by-item maths for one action. */
function eachTime(e) {
  // Read like a recipe: what you pay, then what you sell. Long loot tables
  // keep their biggest items and fold the rest into one line.
  const lines = e.each ?? [];
  const bySize = (a, b) => Math.abs(b.total) - Math.abs(a.total);
  const paying = lines.filter((l) => l.total < 0).sort(bySize);
  const getting = lines.filter((l) => l.total >= 0).sort(bySize);
  // Short recipes show every line; long loot tables keep the three biggest
  // supplies and drops and fold the rest.
  const keep = lines.length <= 6 ? 6 : 3;
  const gp = (v) => `${v >= 0 ? "+" : "−"}${fmt.n(Math.abs(Math.round(v)))}`;
  const action = e.method.action;
  const label = (l) => {
    const each = l.quantity === 1 ? "" : ` (${fmt.n(Math.round(l.price))} each)`;
    // Fractions read as "1 potion per 26 hides".
    const what = l.quantity < 1 && l.quantity > 0 ? `1 ${l.item} per ${Math.round(1 / l.quantity)} ${action}` : `${howMany(l.quantity)} × ${l.item}`;
    if (l.kind === "fee") return `Pay ${fmt.n(Math.round(l.quantity * l.price))} coins`;
    if (l.kind === "sell") return `Sell ${what}${each}`;
    if (l.kind === "value") return what;
    return `Buy ${what}${each}`;
  };
  const beforeTax = (l) => (l.kind === "sell" ? l.total + l.tax * l.quantity : l.total);
  const group = (list, other) => {
    const shown = list.slice(0, keep);
    const rest = list.slice(keep);
    return [
      shown.map((l) => [h("dt", {}, label(l)), h("dd", {}, gp(beforeTax(l)))]),
      rest.length > 0 && [
        h("dt", { class: "faint" }, `${rest.length} ${other}`),
        h("dd", {}, gp(rest.reduce((sum, l) => sum + beforeTax(l), 0))),
      ],
    ];
  };
  const tax = lines.reduce((sum, l) => sum + (l.kind === "sell" ? l.tax * l.quantity : 0), 0);
  const profit = lines.reduce((sum, l) => sum + l.total, 0);
  return h(
    "dl",
    { class: "sums num" },
    group(paying, "other supplies"),
    group(getting, "other drops"),
    tax >= 0.5 && [h("dt", {}, "GE tax"), h("dd", {}, gp(-tax))],
    h("dt", { class: "total" }, profit >= 0 ? "Profit each time" : "Loss each time"),
    h("dd", { class: `total ${profit >= 0 ? "good" : "bad"}` }, gp(profit)),
  );
}
