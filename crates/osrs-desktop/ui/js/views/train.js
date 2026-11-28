// Train and earn: everything this account can make, priced live, so a skill
// can be trained without losing money. All numbers come from the engine.

import { api } from "../api.js";
import { busy, clock, fmt, h, icon, moveBadge, rankMoves } from "../dom.js";
import { icons } from "../icons.js";

const TRAIN_SKILLS = [
  "Crafting", "Fletching", "Smithing", "Cooking", "Herblore", "Magic",
  "Firemaking", "Construction", "Runecraft", "Farming", "Prayer", "Hunter",
];

const TRAIN_LOSS = [
  ["Break even", 0],
  ["Small loss OK", 3],
  ["Any cost", 1000],
];

const TRAIN_SHOW = 12;

export function trainPanel(ctx, page) {
  // Start on a skill goal's skill when it's one recipes train.
  const goalSkill = (ctx.goals ?? []).map((g) => g.goal.kind === "level" && g.done !== true && g.goal.skill).find((s) => s && TRAIN_SKILLS.includes(s));
  ctx.train ??= { skill: goalSkill ?? "", goal: "profit", loss: 0, open: null, showAll: false };
  const state = ctx.train;
  const body = h("div");
  const updated = h("span");
  const refresh = h("button", { class: "btn ghost icon", title: "Refresh prices and stats" }, icon(icons.refresh));
  refresh.addEventListener("click", () => busy(refresh, () => load(true)));

  const skill = h(
    "select",
    { class: "select train-skill", "aria-label": "Skill" },
    h("option", { value: "" }, "All skills"),
    TRAIN_SKILLS.map((s) => h("option", { value: s }, s)),
  );
  skill.value = state.skill;
  skill.addEventListener("change", () => {
    state.skill = skill.value;
    state.open = null;
    load(false);
  });

  // Allowing a loss only matters when chasing XP: sorted by GP, losing
  // options always come last. So the loss choice shows with "Most XP".
  const loss = segmented(
    TRAIN_LOSS,
    () => state.loss,
    (v) => (state.loss = v),
  );
  const goal = segmented(
    [
      ["Most GP", "profit"],
      ["Most XP", "xp"],
    ],
    () => state.goal,
    (v) => {
      state.goal = v;
      loss.hidden = v !== "xp";
    },
  );
  loss.hidden = state.goal !== "xp";

  page.append(
    h("div", { class: "section-bar train-bar", style: { marginTop: 0 } }, skill, goal, loss, h("div", { class: "hero-side", style: { marginLeft: "auto" } }, updated, refresh)),
    body,
  );
  body.append(h("div", { class: "skeleton", style: { height: "320px" } }));
  const ranks = new Map();
  let moves = new Map();
  const keyOf = (o) => `${o.name}|${o.skill}`;
  load(false);
  // New prices arrive every 5 minutes; re-rank in place.
  ctx.onPrices = () => load(false, true);

  function segmented(options, get, set) {
    const el = h("div", { class: "segmented" });
    const draw = () =>
      el.replaceChildren(
        ...options.map(([label, value]) =>
          h(
            "button",
            {
              class: get() === value ? "active" : "",
              onclick: () => {
                set(value);
                draw();
                load(false);
              },
            },
            label,
          ),
        ),
      );
    draw();
    return el;
  }

  async function load(force, live = false) {
    const asked = `${state.skill}|${state.goal}|${state.loss}`;
    if (!live) body.style.opacity = "0.55";
    try {
      const allowed = state.goal === "xp" ? state.loss : 0;
      const view = await api.trainingReport(state.skill || null, state.goal, allowed, force);
      // A newer choice may have been made while this one loaded.
      if (asked !== `${state.skill}|${state.goal}|${state.loss}`) return;
      if (!view) return;
      const found = rankMoves(ranks, view.report.options.map(keyOf));
      moves = live ? found : new Map();
      draw(view);
    } catch (err) {
      body.replaceChildren(
        h("div", { class: "card empty" }, icon(icons.cloudOff), h("h3", {}, "Couldn't price the recipes"), h("p", {}, String(err))),
      );
    } finally {
      body.style.opacity = "";
    }
  }

  function draw(view) {
    const r = view.report;
    updated.replaceChildren(
      h("span", { class: "live", title: "Prices refresh every 5 minutes while the app is open" }, h("span", { class: "dot on" }), `Prices ${clock(view.pricesFetchedAt)}`),
    );
    const parts = [];
    const levelNote = view.skill
      ? view.level != null
        ? `You're level ${view.level} ${view.skill}.`
        : `Your ${view.skill} level is unknown.`
      : "";
    const shown = state.showAll ? r.options : r.options.slice(0, TRAIN_SHOW);
    parts.push(
      section(
        "You can make now",
        shown,
        state.goal !== "xp" || state.loss === 0
          ? "Nothing you can make breaks even at today's prices. Try “Most XP” with a small loss allowed."
          : "Nothing fits. Try another skill.",
      ),
    );
    if (r.options.length > TRAIN_SHOW) {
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
          state.showAll ? "Show fewer" : `Show ${r.options.length - TRAIN_SHOW} more`,
        ),
      );
    }
    if (r.unlocksSoon.length) parts.push(section("Unlocks soon", r.unlocksSoon.slice(0, 5), ""));
    parts.push(
      h(
        "p",
        { class: "hint", style: { marginTop: "18px", textAlign: "center" } },
        levelNote,
        " Materials bought and products sold on the GE, after tax. Per-hour numbers are estimates with bank trips, capped by buy limits and how much sells. ",
        `${fmt.n(view.recipes)} recipes from the wiki.`,
      ),
    );
    body.replaceChildren(...parts);
  }

  function section(title, list, empty) {
    const card = h("div", { class: "card money-list" });
    if (!list.length) card.append(h("div", { class: "empty", style: { padding: "28px" } }, h("p", {}, empty)));
    list.forEach((o, i) => card.append(row(o, i)));
    return h("section", { class: "money-section" }, h("h2", { class: "section-title" }, title), card);
  }

  function perXp(o) {
    const v = o.gpPerXp;
    const text = `${v >= 0 ? "+" : "−"}${Math.abs(v).toFixed(1)} gp/xp`;
    return h("span", { class: `badge ${v >= 0 ? "good-badge" : "bad-badge"}`, title: v >= 0 ? "Makes money while you train" : "Costs money per XP" }, text);
  }

  function row(o, i) {
    const id = `${o.name}|${o.skill}`;
    const isOpen = state.open === id;
    const big = state.goal === "xp" ? o.xpPerHour : o.gpPerHour;
    const sub = [
      `${o.skill} ${o.level}`,
      o.missing ? `needs ${o.missing}` : null,
      state.goal === "xp"
        ? o.gpPerHour != null && `${fmt.compact(Math.round(o.gpPerHour))} gp/hr`
        : o.xpPerHour != null && `${fmt.compact(Math.round(o.xpPerHour))} xp/hr`,
    ].filter(Boolean);
    const item = h(
      "div",
      { class: `money-row ${isOpen ? "open" : ""}` },
      h(
        "button",
        {
          class: "money-main",
          onclick: () => {
            state.open = isOpen ? null : id;
            item.replaceWith(row(o, i));
          },
        },
        h("span", { class: "money-rank num" }, i + 1),
        h(
          "span",
          { class: "grow money-text" },
          h(
            "span",
            { class: "money-name" },
            o.name,
            !o.missing && moveBadge(moves.get(keyOf(o))),
            perXp(o),
            o.warnings.length > 0 && h("span", { class: "warn-dot", title: o.warnings.join("\n") }, icon(icons.alert)),
          ),
          h("span", { class: "hint money-why" }, sub.join(" · ")),
        ),
        h(
          "span",
          { class: "money-gp num" },
          big == null ? "–" : fmt.compact(Math.round(big)),
          h("small", {}, state.goal === "xp" ? " xp/hr" : "/hr"),
        ),
        icon(icons.chevron, "money-chevron"),
      ),
      isOpen && details(o),
    );
    return item;
  }

  function details(o) {
    const each = (n) => fmt.n(Math.round(n));
    const needs = [...o.alsoNeeds, ...o.tools, ...(o.facility ? [o.facility] : [])];
    return h(
      "div",
      { class: "money-details" },
      h(
        "div",
        { class: "details-grid" },
        h(
          "div",
          {},
          h("div", { class: "stat-label" }, "Each time you make it"),
          h(
            "dl",
            { class: "sums num" },
            o.materials.map((m) => [
              h("dt", {}, `Buy ${trimNum(m.quantity)} × ${m.item}`, m.buyLimit ? h("span", { class: "faint" }, ` · limit ${fmt.n(m.buyLimit)}/4h`) : null),
              h("dd", {}, `−${each(m.price * m.quantity)} gp`),
            ]),
            h("dt", {}, `Sell ${trimNum(o.product.quantity)} × ${o.product.item} (after tax)`),
            h("dd", {}, `${each(o.revenuePerAction)} gp`),
            h("dt", { class: "total" }, o.profitPerAction >= 0 ? "Profit" : "Loss"),
            h("dd", { class: "total" }, `${o.profitPerAction >= 0 ? "" : "−"}${each(Math.abs(o.profitPerAction))} gp`),
          ),
          h("p", { class: "hint" }, `${trimNum(o.xpPerAction)} ${o.skill} XP each. Prices are instant buys and sells (the worse of the last trade and the hour's average).`),
          o.offerProfitPerAction != null &&
            h(
              "p",
              { class: "hint" },
              `With patient GE offers (buy ${o.materials.map((m) => `${m.item} near ${each(m.offerPrice ?? m.price)}`).join(", ")}; sell near ${each(o.product.offerPrice ?? o.product.price)}): `,
              h("b", { class: o.offerProfitPerAction >= 0 ? "good" : "bad" }, `${o.offerProfitPerAction >= 0 ? "+" : "−"}${each(Math.abs(o.offerProfitPerAction))} gp each`),
              ", if the offers fill.",
            ),
        ),
        h(
          "div",
          {},
          h("div", { class: "stat-label" }, "Per hour (estimate)"),
          o.actionsPerHour == null
            ? h("p", { class: "hint" }, "Speed unknown for this one.")
            : h(
                "dl",
                { class: "sums num" },
                h("dt", {}, "Made"), h("dd", {}, fmt.n(Math.round(o.actionsPerHour))),
                h("dt", {}, "XP"), h("dd", {}, fmt.n(Math.round(o.xpPerHour))),
                h("dt", { class: "total" }, o.gpPerHour >= 0 ? "Profit" : "Loss"),
                h("dd", { class: "total" }, fmt.gp(Math.round(Math.abs(o.gpPerHour)))),
              ),
          o.limitedBy && h("p", { class: "hint" }, `Limited by ${o.limitedBy}.`),
          h("p", { class: "hint" }, `${fmt.n(o.productTradedLastHour)} traded on the GE last hour.`),
          needs.length > 0 && h("p", { class: "hint" }, `Needs ${needs.join(", ")}.`),
        ),
      ),
      o.warnings.map((w) => h("div", { class: "banner" }, icon(icons.alert), w)),
      h(
        "div",
        { class: "row", style: { justifyContent: "flex-end", marginTop: "12px" } },
        h("button", { class: "btn", onclick: () => api.openUrl(o.wiki) }, "Wiki", icon(icons.external)),
      ),
    );
  }
}

const trimNum = (n) => (Number.isInteger(n) ? String(n) : n.toFixed(2).replace(/\.?0+$/, ""));
