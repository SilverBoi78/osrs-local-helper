// Goals: what you're working toward, how it's going, and which bosses
// you're ready for. Progress and verdicts come from the engine.

import { api } from "../api.js";
import { fmt, h, icon } from "../dom.js";
import { icons } from "../icons.js";

const GOAL_SKILLS = [
  "Attack", "Strength", "Defence", "Ranged", "Prayer", "Magic", "Runecraft", "Construction", "Hitpoints",
  "Agility", "Herblore", "Thieving", "Crafting", "Fletching", "Slayer", "Hunter", "Mining", "Smithing",
  "Fishing", "Cooking", "Firemaking", "Woodcutting", "Farming", "Sailing",
].sort();

const PRESETS = [
  ["Fire cape", { kind: "boss", boss: "TzTok-Jad" }],
  ["Barrows gloves", { kind: "quest", quest: "Recipe for Disaster" }],
  ["Base 70s", { kind: "base", level: 70 }],
  ["Kill Vorkath", { kind: "boss", boss: "Vorkath" }],
];

const VERDICT = { ready: ["Ready", "good"], almost: ["Almost", "warn"], "not-yet": ["Not yet", "bad"] };

export function goals(ctx) {
  ctx.goalsState ??= { open: null };
  const state = ctx.goalsState;
  const week = h("div", { class: "card week" }, h("div", { class: "skeleton", style: { height: "60px" } }));
  const goalCard = h("div", { class: "card" });
  const bossBox = h("div", { class: "boss-grid" }, h("div", { class: "skeleton", style: { height: "200px" } }));

  const page = h(
    "div",
    { class: "page" },
    h("div", { class: "page-head" }, h("h1", {}, "Goals"), h("p", {}, "What you're working toward. Plan, Gear and Money lean toward these.")),
    week,
    goalCard,
    h("h2", { class: "section-title", style: { marginTop: "28px" } }, "Boss readiness"),
    h("p", { class: "hint", style: { margin: "-4px 0 12px" } }, "Requirements and recommended levels from each boss's wiki strategy guide."),
    bossBox,
  );
  loadWeek();
  loadGoals();
  loadBosses();
  return page;

  async function loadWeek() {
    try {
      const p = await api.progress(7);
      const g = p.gains;
      if (!g || !g.total) {
        week.replaceChildren(
          h("div", { class: "stat-label" }, "This week"),
          h("p", { class: "hint", style: { margin: "4px 0 0" } }, g ? "No XP gained in the last 7 days." : "Your history builds up as you use the app: it saves your stats each time it checks the hiscores."),
        );
        return;
      }
      week.replaceChildren(
        h("div", { class: "row", style: { justifyContent: "space-between", alignItems: "baseline" } }, h("div", { class: "stat-label" }, "This week"), h("span", { class: "faint" }, `${p.snapshots} snapshots`)),
        h("div", { class: "week-total num" }, `+${fmt.compact(g.total)} XP`),
        h(
          "div",
          { class: "facts" },
          g.skills.slice(0, 5).map(([skill, xp]) => h("span", {}, `${skill} `, h("b", { class: "num" }, `+${fmt.compact(xp)}`))),
          g.levels.length ? h("span", { class: "good" }, `${g.levels.reduce((a, [, n]) => a + n, 0)} levels gained`) : null,
        ),
      );
    } catch {
      week.remove();
    }
  }

  async function loadGoals() {
    let list = [];
    try {
      list = await api.goalsList();
      ctx.goals = list;
    } catch (err) {
      goalCard.replaceChildren(h("p", { class: "error-text" }, String(err)));
      return;
    }
    const rows = list.map((g) =>
      h(
        "div",
        { class: "goal-row" },
        h(
          "div",
          { class: "grow" },
          h("div", { class: "goal-label" }, g.done === true ? icon(icons.check, "good") : null, g.label),
          g.fraction != null && h("div", { class: "goal-bar" }, h("span", { style: { width: `${Math.round(g.fraction * 100)}%` } })),
          g.detail && h("div", { class: "hint" }, g.detail),
        ),
        h("button", { class: "btn ghost icon", title: "Remove goal", onclick: async () => (await api.goalRemove(g.id), loadGoals()) }, icon(icons.cross)),
      ),
    );
    goalCard.replaceChildren(
      h("h2", {}, "Your goals"),
      rows.length ? h("div", { class: "goal-list" }, rows) : h("p", { class: "hint" }, "No goals yet. Pick one below, or add your own."),
      addForm(),
    );
  }

  function addForm() {
    const kind = h(
      "select",
      { class: "select train-skill" },
      h("option", { value: "level" }, "A skill level"),
      h("option", { value: "base" }, "Base levels"),
      h("option", { value: "boss" }, "Kill a boss"),
      h("option", { value: "quest" }, "Finish a quest"),
      h("option", { value: "custom" }, "Something else"),
    );
    const fields = h("div", { class: "row", style: { flexWrap: "wrap" } });
    const drawFields = () => {
      const k = kind.value;
      const parts = [
        k === "level" ? h("select", { class: "select train-skill", name: "skill" }, GOAL_SKILLS.map((s) => h("option", { value: s }, s))) : null,
        k === "level" || k === "base" ? h("input", { class: "input plan-target", type: "number", min: 2, max: 99, value: k === "base" ? 70 : 99, name: "level" }) : null,
        k === "boss" ? h("input", { class: "input", name: "boss", placeholder: "e.g. Zulrah" }) : null,
        k === "quest" ? h("input", { class: "input", name: "quest", placeholder: "e.g. Desert Treasure II" }) : null,
        k === "custom" ? h("input", { class: "input", name: "text", placeholder: "e.g. Get a dragon pickaxe" }) : null,
      ];
      fields.replaceChildren(...parts.filter(Boolean));
    };
    kind.addEventListener("change", drawFields);
    drawFields();
    const add = h("button", { class: "btn primary" }, "Add goal");
    add.addEventListener("click", async () => {
      const get = (n) => fields.querySelector(`[name=${n}]`)?.value?.trim();
      const k = kind.value;
      const goal =
        k === "level" ? { kind: "level", skill: get("skill"), level: Number(get("level")) }
        : k === "base" ? { kind: "base", level: Number(get("level")) }
        : k === "boss" ? { kind: "boss", boss: get("boss") }
        : k === "quest" ? { kind: "quest", quest: get("quest") }
        : { kind: "custom", text: get("text") };
      if (Object.values(goal).some((v) => v === "" || v == null || Number.isNaN(v))) return;
      await api.goalAdd(goal);
      loadGoals();
    });
    return h(
      "div",
      { class: "goal-add" },
      h("div", { class: "quick" }, h("span", { class: "hint" }, "Quick add"), PRESETS.map(([label, goal]) => h("button", { class: "chip", onclick: async () => (await api.goalAdd(goal), loadGoals()) }, label))),
      h("div", { class: "row", style: { flexWrap: "wrap", marginTop: "12px" } }, kind, fields, add),
    );
  }

  async function loadBosses() {
    try {
      const list = await api.bossesReadiness();
      bossBox.replaceChildren(...list.map(bossCard));
    } catch (err) {
      bossBox.replaceChildren(h("p", { class: "error-text" }, String(err)));
    }
  }

  function bossCard(v) {
    const r = v.readiness;
    const [label, cls] = VERDICT[r.verdict];
    const isOpen = state.open === r.boss.id;
    const top = r.missing[0] ?? (r.levelGaps[0] ? gapText(r.levelGaps[0]) : null) ?? r.unconfirmed[0] ?? "All set";
    const card = h(
      "div",
      { class: `card boss ${isOpen ? "open" : ""}` },
      h(
        "button",
        {
          class: "boss-head",
          onclick: () => {
            state.open = isOpen ? null : r.boss.id;
            card.replaceWith(bossCard(v));
          },
        },
        h("span", { class: "boss-name" }, r.boss.name),
        h("span", { class: `badge verdict ${cls}` }, label),
        h("span", { class: "hint boss-top" }, top),
      ),
      isOpen && bossDetails(v),
    );
    return card;
  }

  function gapText(g) {
    return g.have == null ? `${g.skill} level unknown (${g.recommended} recommended)` : `+${g.recommended - g.have} ${g.skill} (${g.recommended} recommended)`;
  }

  function bossDetails(v) {
    const r = v.readiness;
    const list = (title, items, kind) =>
      items.length
        ? h("div", {}, h("div", { class: "stat-label" }, title), h("ul", { class: "reqs" }, items.map((t) => h("li", { class: `req req-${kind}` }, icon(kind === "met" ? icons.check : kind === "unmet" ? icons.cross : icons.question), h("span", {}, t)))))
        : null;
    return h(
      "div",
      { class: "boss-details" },
      list("Missing", r.missing, "unmet"),
      list("Recommended levels", r.levelGaps.map(gapText), "unmet"),
      list("Can't confirm", r.unconfirmed, "unknown"),
      list("Check yourself", r.checkYourself, "unknown"),
      h(
        "div",
        { class: "facts", style: { marginTop: "10px" } },
        h("span", {}, "Kills ", h("b", { class: "num" }, r.kills ?? "none yet")),
        r.style && h("span", {}, "Judged for ", h("b", {}, r.style)),
        v.dps && h("span", {}, "Your gear ", h("b", { class: "num" }, `${v.dps.dps.toFixed(2)} DPS`), ` · ~${Math.round(v.dps.secondsToKill)} s a kill`),
      ),
      r.boss.notes.length ? h("p", { class: "hint" }, r.boss.notes.join(" ")) : null,
      h(
        "div",
        { class: "row", style: { justifyContent: "flex-end", marginTop: "10px" } },
        h("button", { class: "btn ghost", onclick: async () => (await api.goalAdd({ kind: "boss", boss: r.boss.name }), loadGoals()) }, "Set as goal"),
        r.boss.monster && h("button", { class: "btn ghost", onclick: () => ((ctx.gear ??= { onTask: false, budget: 10_000_000, editing: null, style: null }).monster = r.boss.monster, ctx.navigate("gear")) }, "Gear for it"),
        h("button", { class: "btn", onclick: () => api.openUrl(r.boss.wiki) }, "Guide", icon(icons.external)),
      ),
    );
  }
}
