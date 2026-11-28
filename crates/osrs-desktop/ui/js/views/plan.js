// Plan: from your current level to a goal, three ways (fastest, cheapest,
// most AFK). All numbers come from the engine's planner.

import { api } from "../api.js";
import { fmt, h, icon } from "../dom.js";
import { icons } from "../icons.js";

const PLAN_SKILLS = [
  "Attack", "Strength", "Defence", "Ranged", "Prayer", "Magic", "Runecraft", "Construction",
  "Hitpoints", "Agility", "Herblore", "Thieving", "Crafting", "Fletching", "Slayer", "Hunter",
  "Mining", "Smithing", "Fishing", "Cooking", "Firemaking", "Woodcutting", "Farming", "Sailing",
].sort();

const GOALS = [
  ["fastest", "Fastest", "Most XP per hour"],
  ["cheapest", "Cheapest", "Least GP spent per XP"],
  ["afk", "Most AFK", "Least attention"],
];

export function plan(ctx) {
  // Start on the first skill goal, if there is one.
  const levelGoal = (ctx.goals ?? []).find((g) => g.goal.kind === "level" && g.done !== true);
  ctx.plan ??= levelGoal ? { skill: levelGoal.goal.skill, target: levelGoal.goal.level } : { skill: "Woodcutting", target: 99 };
  const state = ctx.plan;
  const body = h("div");

  const skill = h("select", { class: "select train-skill", "aria-label": "Skill" }, PLAN_SKILLS.map((s) => h("option", { value: s }, s)));
  skill.value = state.skill;
  const target = h("input", {
    class: "input plan-target",
    type: "number",
    min: 2,
    max: 99,
    value: state.target,
    "aria-label": "Target level",
  });
  let timer;
  const changed = () => {
    state.skill = skill.value;
    state.target = Math.max(2, Math.min(99, Number(target.value) || 99));
    clearTimeout(timer);
    timer = setTimeout(load, 250);
  };
  skill.addEventListener("change", changed);
  target.addEventListener("input", changed);

  const page = h(
    "div",
    { class: "page" },
    h("div", { class: "page-head" }, h("h1", {}, "Plan"), h("p", {}, "Pick a skill and a goal. Three ways to get there from where you are.")),
    h(
      "div",
      { class: "section-bar train-bar", style: { marginTop: 0, justifyContent: "flex-start" } },
      skill,
      h("label", { class: "plan-to" }, "to level", target),
    ),
    body,
  );
  body.append(h("div", { class: "skeleton", style: { height: "260px" } }));
  load();
  // Prices feed the GP side of the plans; redo them when prices update.
  ctx.onPrices = () => load();
  return page;

  async function load() {
    const asked = `${state.skill}|${state.target}`;
    body.style.opacity = "0.55";
    try {
      const view = await api.trainingPlan(state.skill, state.target);
      if (asked !== `${state.skill}|${state.target}` || !view) return;
      draw(view);
    } catch (err) {
      body.replaceChildren(h("div", { class: "card empty" }, icon(icons.cloudOff), h("h3", {}, "Couldn't make a plan"), h("p", {}, String(err))));
    } finally {
      body.style.opacity = "";
    }
  }

  function draw(view) {
    const head = h(
      "p",
      { class: "plan-summary" },
      h("b", {}, `${view.skill} ${view.currentLevel} → ${view.targetLevel}`),
      ` · ${fmt.n(view.xpNeeded)} XP to go`,
      view.xpEstimated ? h("span", { class: "faint" }, " (your XP is estimated from WikiSync)") : null,
    );
    if (view.currentLevel >= view.targetLevel) {
      return body.replaceChildren(head, h("div", { class: "card empty" }, h("h3", {}, "Already there"), h("p", {}, "Pick a higher level.")));
    }
    if (!view.methods) {
      return body.replaceChildren(
        head,
        h(
          "div",
          { class: "card empty" },
          icon(icons.flag),
          h("h3", {}, `No ${view.skill} methods in the app yet`),
          h("p", {}, "The planner covers skills with training data (Woodcutting, Mining, Fishing so far) and every skill that makes things from recipes. More are coming; contributions welcome."),
        ),
      );
    }
    const cards = GOALS.map(([key, title, sub]) => planCard(view[key], title, sub));
    const extras = [];
    if (view.unlocks.length) {
      extras.push(
        h(
          "div",
          { class: "banner" },
          icon(icons.trend),
          h(
            "span",
            { class: "grow" },
            view.unlocks
              .map((u) => `${u.levelsAway} more level${u.levelsAway === 1 ? "" : "s"} unlocks ${u.method.name} (${fmt.compact(Math.round(u.xpPerHour))} XP/h vs ${fmt.compact(Math.round(u.bestNowXpPerHour))} now)`)
              .join(" · "),
          ),
        ),
      );
    }
    if (view.excluded.length) {
      extras.push(
        h("p", { class: "hint", style: { marginTop: "12px" } }, "Left out: ", view.excluded.map((e) => `${e.name} (${e.reason})`).join("; "), "."),
      );
    }
    extras.push(
      h(
        "p",
        { class: "hint", style: { marginTop: "12px", textAlign: "center" } },
        "XP rates from the wiki's training guides, with the gear they assume, or estimated from recipes. GP at today's prices.",
      ),
    );
    body.replaceChildren(head, h("div", { class: "plan-grid" }, cards), ...extras);
  }

  function planCard(p, title, sub) {
    const money = p.gp >= 0 ? `+${fmt.compact(Math.round(p.gp))} gp` : `−${fmt.compact(Math.round(-p.gp))} gp`;
    return h(
      "div",
      { class: "card plan-card" },
      h("div", { class: "plan-title" }, title, h("span", { class: "hint" }, sub)),
      h(
        "div",
        { class: "plan-total num" },
        hours(p.hours),
        p.incomplete ? h("small", { title: "Some levels have no method in the data yet" }, " + gaps") : null,
      ),
      h("div", { class: `plan-gp num ${p.gp > 0 ? "good" : p.gp < 0 ? "bad" : "faint"}` }, p.gp === 0 ? "No GP cost" : money),
      h(
        "ol",
        { class: "plan-route" },
        p.segments.map((s) =>
          h(
            "li",
            { class: s.method ? "" : "gap" },
            h("span", { class: "plan-levels num" }, `${s.fromLevel}–${s.toLevel}`),
            h(
              "span",
              { class: "plan-step" },
              s.method
                ? h("button", { class: "link", onclick: () => api.openUrl(s.method.wiki), title: s.method.note ?? "" }, s.method.name)
                : "No method in the data",
              h("span", { class: "hint" }, s.hours != null ? hours(s.hours) : ""),
            ),
          ),
        ),
      ),
    );
  }
}

function hours(h) {
  if (h < 1) return `${Math.max(1, Math.round(h * 60))} min`;
  if (h < 10) return `${h.toFixed(1)} h`;
  return `${Math.round(h)} h`;
}
