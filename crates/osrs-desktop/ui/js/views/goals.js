// Goals: what you're working toward, the next step for each, and which
// bosses you're ready for. Progress, next steps and verdicts come from the
// engine; this screen only adds time estimates from the planner.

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
  let goalList = null;
  let bossList = null;
  let weekGains = null;
  // Planner hours per "Skill|level", filled in as they arrive.
  const eta = new Map();
  const week = h("div", { class: "card week" }, h("div", { class: "skeleton", style: { height: "60px" } }));
  const goalCard = h("div", { class: "card" });
  const bossBox = h("div", { class: "boss-grid" }, h("div", { class: "skeleton", style: { height: "200px" } }));

  const page = h(
    "div",
    { class: "page" },
    h("div", { class: "page-head" }, h("h1", {}, "Goals"), h("p", {}, "What you're working toward, and the next step for each. Plan, Gear and Train and earn start from your goals.")),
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
      weekGains = g;
      if (goalList) drawGoals();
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
    try {
      goalList = await api.goalsList();
      ctx.goals = goalList;
    } catch (err) {
      goalCard.replaceChildren(h("p", { class: "error-text" }, String(err)));
      return;
    }
    drawGoals();
    loadEtas();
    // The boss cards show which bosses are already goals.
    if (bossList) drawBosses();
  }

  // Hours with the fastest plan, for goals with a skill to train.
  async function loadEtas() {
    for (const g of goalList) {
      const t = g.train;
      const key = t && `${t.skill}|${t.level}`;
      if (!t || eta.has(key)) continue;
      eta.set(key, null);
      try {
        const view = await api.trainingPlan(t.skill, t.level);
        const f = view?.methods ? view.fastest : null;
        if (f && f.hours > 0 && !f.incomplete) {
          eta.set(key, f.hours);
          drawGoals();
        }
      } catch {
        // No estimate; the row still has its next step.
      }
    }
  }

  const refreshGoals = async (p) => (await p, loadGoals());

  function drawGoals() {
    // Open goals first, finished ones after.
    const sorted = [...goalList].sort((a, b) => (a.done === true) - (b.done === true));
    goalCard.replaceChildren(
      h("h2", {}, "Your goals"),
      sorted.length ? h("div", { class: "goal-list" }, sorted.map(goalRow)) : h("p", { class: "hint" }, "No goals yet. Pick one below, or add your own."),
      addForm(),
    );
  }

  function goalRow(g) {
    const done = g.done === true;
    const mark = g.manual
      ? h("input", {
          type: "checkbox",
          class: "goal-tick",
          checked: done,
          title: done ? "Untick" : "Tick it off",
          "aria-label": `${g.label} done`,
          onchange: (e) => refreshGoals(api.goalSetDone(g.id, e.target.checked)),
        })
      : done
        ? icon(icons.check, "good")
        : null;
    const verdict = !done && g.boss ? VERDICT[g.boss.verdict] : null;
    return h(
      "div",
      { class: `goal-row ${done ? "done" : ""}` },
      h(
        "div",
        { class: "grow" },
        h("div", { class: "goal-label" }, mark, h("span", {}, g.label), verdict && h("span", { class: `badge ${verdict[1]}` }, verdict[0])),
        g.fraction != null && !done && h("div", { class: "goal-bar" }, h("span", { style: { width: `${Math.round(g.fraction * 100)}%` } })),
        detailLine(g),
        !done && nextLine(g),
      ),
      h("div", { class: "goal-actions" }, done ? null : goalActions(g), h("button", { class: "btn ghost icon", title: "Remove goal", "aria-label": `Remove ${g.label}`, onclick: () => refreshGoals(api.goalRemove(g.id)) }, icon(icons.cross))),
    );
  }

  function detailLine(g) {
    const parts = [g.detail];
    // This week's XP in the goal's skill, when there's history.
    if (g.goal.kind === "level" && g.done !== true) {
      const gained = weekGains?.skills?.find(([s]) => s === g.goal.skill)?.[1];
      if (gained) parts.push(`+${fmt.compact(gained)} this week`);
    }
    const text = parts.filter(Boolean).join(" · ");
    return text ? h("div", { class: "hint" }, text) : null;
  }

  function nextLine(g) {
    const hours = g.train ? eta.get(`${g.train.skill}|${g.train.level}`) : null;
    const time = hours ? `${g.train.skill} to ${g.train.level}: about ${hoursText(hours)} with the fastest plan.` : null;
    const text = [g.next, time].filter(Boolean).join(" ");
    return text ? h("div", { class: "goal-next" }, icon(icons.arrow), h("span", {}, text)) : null;
  }

  function goalActions(g) {
    return [
      g.train &&
        h(
          "button",
          {
            class: "btn ghost",
            title: `Plan ${g.train.skill} to ${g.train.level}`,
            onclick: () => {
              ctx.plan = { skill: g.train.skill, target: g.train.level };
              ctx.navigate("plan");
            },
          },
          "Plan",
        ),
      g.boss?.monster && h("button", { class: "btn ghost", onclick: () => openGear(g.boss.monster) }, "Gear"),
      g.wiki && h("button", { class: "btn ghost", title: "Open the wiki guide", onclick: () => api.openUrl(g.wiki) }, "Guide", icon(icons.external)),
    ];
  }

  function openGear(monster) {
    (ctx.gear ??= { onTask: false, budget: 10_000_000, editing: null, style: null }).monster = monster;
    ctx.navigate("gear");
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
        k === "boss" ? h("input", { class: "input", name: "boss", placeholder: "e.g. Zulrah", list: "goal-bosses", autocomplete: "off" }) : null,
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
      await refreshGoals(api.goalAdd(goal));
    });
    return h(
      "div",
      { class: "goal-add" },
      h("div", { class: "quick" }, h("span", { class: "hint" }, "Quick add"), PRESETS.map(([label, goal]) => h("button", { class: "chip", onclick: () => refreshGoals(api.goalAdd(goal)) }, label))),
      h("div", { class: "row", style: { flexWrap: "wrap", marginTop: "12px" } }, kind, fields, add),
      h("datalist", { id: "goal-bosses" }, ["TzTok-Jad", ...(bossList ?? []).map((v) => v.readiness.boss.name)].map((n) => h("option", { value: n }))),
    );
  }

  async function loadBosses() {
    try {
      bossList = await api.bossesReadiness();
      drawBosses();
      // The boss box in the add form suggests these names.
      if (goalList) drawGoals();
    } catch (err) {
      bossBox.replaceChildren(h("p", { class: "error-text" }, String(err)));
    }
  }

  function drawBosses() {
    bossBox.replaceChildren(...bossList.map(bossCard));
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

  function isGoal(bossId) {
    return (goalList ?? []).some((g) => g.boss?.id === bossId);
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
        isGoal(r.boss.id)
          ? h("span", { class: "hint boss-is-goal" }, icon(icons.check, "good"), "In your goals")
          : h("button", { class: "btn ghost", onclick: () => refreshGoals(api.goalAdd({ kind: "boss", boss: r.boss.name })) }, "Set as goal"),
        r.boss.monster && h("button", { class: "btn ghost", onclick: () => openGear(r.boss.monster) }, "Gear for it"),
        h("button", { class: "btn", onclick: () => api.openUrl(r.boss.wiki) }, "Guide", icon(icons.external)),
      ),
    );
  }
}

function hoursText(h) {
  if (h < 1) return `${Math.max(5, Math.round((h * 60) / 5) * 5)} min`;
  return h < 10 ? `${Math.round(h * 2) / 2} h` : `${Math.round(h)} h`;
}
