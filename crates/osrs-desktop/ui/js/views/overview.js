import { api } from "../api.js";
import { ago, busy, fmt, h, icon } from "../dom.js";
import { icons } from "../icons.js";
import { topPicks } from "./money.js";

const categories = ["combat", "gathering", "artisan", "support"];

export function overview(ctx) {
  const page = h("div", { class: "page" });
  let tab = "skills";
  let picks = null;

  if (ctx.player) draw(ctx.player);
  else page.append(h("div", { class: "skeleton", style: { height: "120px" } }));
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
    const refresh = h(
      "button",
      { class: "btn ghost icon", title: "Refresh from the hiscores" },
      icon(icons.refresh),
    );
    refresh.addEventListener("click", () => busy(refresh, () => load(true)));

    const stat = (label, value) =>
      h("div", {}, h("div", { class: "stat-label" }, label), h("div", { class: "stat-value num" }, value));

    const hero = h(
      "div",
      { class: "card" },
      h(
        "div",
        { class: "hero" },
        h(
          "div",
          {},
          h("h1", { class: "selectable" }, p.name),
          h(
            "div",
            { class: "hero-stats" },
            stat("Combat", `${p.combat.exact ? "" : "≥ "}${p.combat.value}`),
            stat("Total level", fmt.n(p.totalLevel)),
            stat("Total XP", fmt.compact(p.totalXp)),
          ),
        ),
        h("div", { class: "hero-side" }, h("span", {}, `Updated ${ago(p.fetchedAt)}`), refresh),
      ),
      p.origin === "stale" &&
        h(
          "div",
          { class: "banner" },
          icon(icons.cloudOff),
          `Couldn't reach the hiscores, so this is your saved data from ${ago(p.fetchedAt)}.`,
        ),
    );

    const content = h("div");
    const tabs = h("div", { class: "segmented" });
    const legend = h(
      "div",
      { class: "legend" },
      categories.map((c) => h("span", { class: `cat-${c}` }, h("i", { class: "dot" }), cap(c))),
    );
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
      legend.style.visibility = tab === "skills" ? "visible" : "hidden";
      content.replaceChildren(tab === "skills" ? skills(p) : activities(p));
    };
    const switchTab = (t) => {
      tab = t;
      drawTabs();
    };
    drawTabs();

    page.replaceChildren(hero, picks ?? (picks = topPicks(ctx)), h("div", { class: "section-bar" }, tabs, legend), content);
  }
}

function skills(p) {
  const tiles = p.skills.map((s) => {
    const known = s.level != null;
    let sub = "Not ranked on the hiscores yet";
    if (s.fromWikiSync) sub = "From WikiSync";
    else if (known) sub = s.xpToNext == null ? `${fmt.compact(s.xp)} XP` : `${fmt.n(s.xpToNext)} XP to ${s.level + 1}`;
    const title = s.fromWikiSync
      ? `${s.name}: level ${s.level} from WikiSync (too low for the hiscores to rank)`
      : known
        ? `${s.name}: ${fmt.n(s.xp)} XP, rank ${fmt.n(s.rank)}`
        : `${s.name}: level unknown`;
    return h(
      "div",
      { class: `skill cat-${s.category ?? "none"} ${known ? "" : "unknown"}`, title },
      h("div", { class: "skill-name" }, h("i", { class: "dot" }), s.name),
      h("div", { class: "skill-level num" }, known ? s.level : "–"),
      h("div", { class: "skill-sub num" }, sub),
      h("div", { class: "bar" }, h("span", { style: { width: `${Math.round((s.progress ?? 0) * 100)}%` } })),
    );
  });
  const unknown = p.skills.some((s) => s.level == null);
  return h(
    "div",
    {},
    h("div", { class: "skills" }, tiles),
    unknown &&
      h(
        "p",
        { class: "hint", style: { marginTop: "14px" } },
        "A dash means the hiscores don't rank that skill for you yet, so its level is unknown.",
      ),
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
