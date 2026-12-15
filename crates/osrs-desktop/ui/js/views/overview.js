import { api } from "../api.js";
import { ago, busy, fmt, h, icon } from "../dom.js";
import { icons } from "../icons.js";
import { skillIcon } from "../skill-icons.js";
import { topPicks } from "./money.js";

// Two columns of similar height: 7 + 5 skills, then 8 + 4.
const COLUMNS = [
  ["combat", "gathering"],
  ["artisan", "support"],
];
const MAX_LEVEL = 99;

export function overview(ctx) {
  const page = h("div", { class: "page overview" });
  let tab = "skills";
  let picks = null;

  if (ctx.player) draw(ctx.player);
  else page.append(h("div", { class: "skeleton", style: { height: "132px" } }));
  load(false);
  return page;

  async function load(force) {
    try {
      ctx.player = await api.getPlayer(force);
      ctx.updateSidebar();
      draw(ctx.player);
    } catch (err) {
      if (!ctx.player) drawError(err);
    }
  }

  function drawError(err) {
    const retry = h("button", { class: "btn", onclick: () => busy(retry, () => load(true)) }, "Try again");
    page.replaceChildren(
      h(
        "div",
        { class: "card empty" },
        icon(icons.cloudOff),
        h("h3", {}, "Couldn't load your stats"),
        h("p", {}, String(err)),
        retry,
      ),
    );
  }

  function draw(p) {
    const content = h("div");
    const tabs = h("div", { class: "segmented" });
    const drawTabs = () => {
      tabs.replaceChildren(
        h("button", { class: tab === "skills" ? "active" : "", onclick: () => switchTab("skills") }, "Skills"),
        h(
          "button",
          { class: tab === "activities" ? "active" : "", onclick: () => switchTab("activities") },
          "Activities",
          h("span", { class: "count" }, p.activities.length),
        ),
      );
      content.replaceChildren(tab === "skills" ? skills(p) : activities(p));
    };
    const switchTab = (t) => {
      tab = t;
      drawTabs();
    };
    drawTabs();

    page.replaceChildren(
      profile(p, () => load(true)),
      picks ?? (picks = topPicks(ctx)),
      h("section", { class: "section" }, h("div", { class: "section-head" }, h("h2", {}, "Stats"), tabs), content),
    );
  }
}

/** Name, the big three numbers, and a ring for total level. */
function profile(p, refresh) {
  const btn = h("button", { class: "btn ghost icon", title: "Refresh from the hiscores" }, icon(icons.refresh));
  btn.addEventListener("click", () => busy(btn, refresh));
  const max = p.skills.length * MAX_LEVEL;
  const maxed = p.skills.filter((s) => s.level >= MAX_LEVEL).length;
  const best = p.skills.reduce((top, s) => ((s.xp ?? 0) > (top?.xp ?? 0) ? s : top), null);
  const stat = (label, value, title) =>
    h("div", { class: "profile-stat", title }, h("span", { class: "stat-value num" }, value), h("span", { class: "stat-label" }, label));
  return h(
    "div",
    { class: "profile" },
    ring(p.totalLevel ?? 0, max),
    h(
      "div",
      { class: "profile-main" },
      h("h1", { class: "selectable" }, p.name),
      h(
        "div",
        { class: "profile-stats" },
        stat("Combat", `${p.combat.exact ? "" : "≥ "}${p.combat.value}`),
        stat("Total XP", fmt.compact(p.totalXp), `${fmt.n(p.totalXp)} XP`),
        maxed ? stat(maxed === 1 ? "Skill at 99" : "Skills at 99", maxed) : best && stat(`Best: ${best.name}`, best.level),
      ),
    ),
    h("div", { class: "profile-side" }, h("span", {}, `Updated ${ago(p.fetchedAt)}`), btn),
    p.origin === "stale" &&
      h(
        "div",
        { class: "banner" },
        icon(icons.cloudOff),
        `Couldn't reach the hiscores, so this is your saved data from ${ago(p.fetchedAt)}.`,
      ),
  );
}

function ring(value, max) {
  const r = 42;
  const c = 2 * Math.PI * r;
  const frac = max ? Math.min(1, value / max) : 0;
  const el = h("div", {
    class: "ring",
    title: `Total level ${fmt.n(value)} of ${fmt.n(max)}`,
    html: `<svg viewBox="0 0 100 100" aria-hidden="true"><circle cx="50" cy="50" r="${r}" class="ring-track"/><circle cx="50" cy="50" r="${r}" class="ring-fill" stroke-dasharray="${c}" stroke-dashoffset="${c * (1 - frac)}"/></svg>`,
  });
  el.append(h("div", { class: "ring-text" }, h("b", { class: "num" }, fmt.n(value)), h("span", {}, "total")));
  return el;
}

function skills(p) {
  const byCat = new Map();
  for (const s of p.skills) {
    const cat = s.category ?? "support";
    if (!byCat.has(cat)) byCat.set(cat, []);
    byCat.get(cat).push(s);
  }
  const group = (cat) => {
    const list = byCat.get(cat);
    if (!list?.length) return null;
    const total = list.reduce((sum, s) => sum + (s.level ?? 0), 0);
    return h(
      "div",
      { class: `skill-group cat-${cat}` },
      h("div", { class: "skill-group-head" }, h("span", {}, cap(cat)), h("span", { class: "num", title: `${cap(cat)} levels added up` }, fmt.n(total))),
      list.map(skillRow),
    );
  };
  const unknown = p.skills.some((s) => s.level == null);
  return h(
    "div",
    {},
    h(
      "div",
      { class: "skill-columns" },
      COLUMNS.map((cats) => h("div", { class: "skill-column" }, cats.map(group))),
    ),
    unknown &&
      h("p", { class: "hint", style: { marginTop: "14px" } }, "A dash means the hiscores don't rank that skill for you yet, so its level is unknown."),
  );
}

function skillRow(s) {
  const known = s.level != null;
  const maxed = known && s.level >= MAX_LEVEL;
  let sub = "Not ranked yet";
  if (s.fromWikiSync) sub = "From WikiSync";
  else if (maxed) sub = `${fmt.compact(s.xp)} XP`;
  else if (known) sub = s.xpToNext == null ? `${fmt.compact(s.xp)} XP` : `${fmt.compact(s.xpToNext)} to ${s.level + 1}`;
  const title = s.fromWikiSync
    ? `${s.name}: level ${s.level} from WikiSync (too low for the hiscores to rank)`
    : known
      ? `${s.name}: ${fmt.n(s.xp)} XP${s.rank ? `, rank ${fmt.n(s.rank)}` : ""}`
      : `${s.name}: level unknown`;
  const pct = maxed ? 100 : Math.round((s.progress ?? 0) * 100);
  return h(
    "div",
    { class: `skill-row ${known ? "" : "unknown"} ${maxed ? "maxed" : ""}`, title },
    h("span", { class: "skill-icon" }, icon(skillIcon(s.name))),
    h(
      "div",
      { class: "skill-mid" },
      h("div", { class: "skill-line" }, h("span", { class: "skill-name" }, s.name), h("span", { class: "skill-sub num" }, sub)),
      h("div", { class: "skill-bar" }, h("span", { style: { width: `${pct}%` } })),
    ),
    h("span", { class: "skill-level num" }, known ? s.level : "–"),
  );
}

function activities(p) {
  if (!p.activities.length) {
    return h(
      "div",
      { class: "card empty" },
      h("h3", {}, "Nothing here yet"),
      h("p", {}, "Boss kills, clue scrolls and minigames show up once the hiscores rank you in them."),
    );
  }
  const sorted = [...p.activities].sort((a, b) => a.name.localeCompare(b.name));
  return h(
    "div",
    { class: "card activities" },
    sorted.map((a) =>
      h(
        "div",
        { class: "activity" },
        h("span", {}, a.name),
        h(
          "span",
          { class: "num" },
          h("span", { class: "activity-score" }, fmt.n(a.score)),
          a.rank != null && h("span", { class: "activity-rank" }, `#${fmt.n(a.rank)}`),
        ),
      ),
    ),
  );
}

const cap = (s) => s[0].toUpperCase() + s.slice(1);
