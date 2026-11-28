// Gear: what you wear, your DPS against a monster, and the best upgrades
// for a budget. All numbers come from the engine.

import { api } from "../api.js";
import { busy, fmt, h, icon } from "../dom.js";
import { icons } from "../icons.js";

const SLOT_ORDER = ["head", "cape", "neck", "ammo", "weapon", "body", "shield", "legs", "hands", "feet", "ring"];
const SLOT_LABEL = { head: "Head", cape: "Cape", neck: "Neck", ammo: "Ammo", weapon: "Weapon", body: "Body", shield: "Shield", legs: "Legs", hands: "Hands", feet: "Feet", ring: "Ring" };

export function gear(ctx) {
  // Start on the first boss goal, if there is one.
  const bossGoal = (ctx.goals ?? []).find((g) => g.goal.kind === "boss" && g.done !== true);
  ctx.gear ??= { monster: bossGoal?.goal.boss ?? "Vorkath", onTask: false, budget: 10_000_000, editing: null, style: null };
  const state = ctx.gear;
  const slotsCard = h("div", { class: "card gear-slots" }, h("div", { class: "skeleton", style: { height: "380px" } }));
  const dpsCard = h("div", { class: "card gear-dps" });
  const upgradesBox = h("div");

  const monster = h("input", { class: "input", value: state.monster, placeholder: "Monster, e.g. Vorkath", "aria-label": "Monster", autocomplete: "off" });
  const monsterList = h("ul", { class: "suggestions", hidden: true });
  const task = h("input", { type: "checkbox", checked: state.onTask });
  const budget = h("input", { class: "input gear-budget", value: fmt.compact(state.budget), "aria-label": "Budget" });

  let mt;
  monster.addEventListener("input", () => {
    clearTimeout(mt);
    mt = setTimeout(async () => {
      const q = monster.value.trim();
      if (!q) return (monsterList.hidden = true);
      const names = await api.monsterSearch(q).catch(() => []);
      monsterList.replaceChildren(
        ...names.map((n) =>
          h("li", { onmousedown: (e) => (e.preventDefault(), pickMonster(n)) }, n),
        ),
      );
      monsterList.hidden = !names.length;
    }, 150);
  });
  monster.addEventListener("keydown", (e) => {
    if (e.key === "Enter") pickMonster(monster.value);
  });
  monster.addEventListener("blur", () => setTimeout(() => (monsterList.hidden = true), 120));
  task.addEventListener("change", () => {
    state.onTask = task.checked;
    refreshDps();
  });
  const findUpgrades = h("button", { class: "btn primary" }, "Best setup");
  findUpgrades.addEventListener("click", () => busy(findUpgrades, loadUpgrades));
  // Which combat style to build for; empty means the worn weapon's style.
  const styleSeg = h("div", { class: "segmented" });
  const drawStyle = () =>
    styleSeg.replaceChildren(
      ...[
        ["Melee", "melee"],
        ["Ranged", "ranged"],
        ["Magic", "magic"],
      ].map(([label, v]) =>
        h(
          "button",
          {
            class: state.style === v ? "active" : "",
            onclick: () => {
              state.style = v;
              drawStyle();
              upgradesBox.replaceChildren();
            },
          },
          label,
        ),
      ),
    );
  drawStyle();

  const page = h(
    "div",
    { class: "page" },
    h("div", { class: "page-head" }, h("h1", {}, "Gear"), h("p", {}, "Your DPS against a monster, and the upgrades worth buying.")),
    h(
      "div",
      { class: "gear-grid" },
      slotsCard,
      h(
        "div",
        { class: "gear-side" },
        h(
          "div",
          { class: "card" },
          h("div", { class: "field" }, h("label", {}, "Against"), h("div", { class: "search gear-monster" }, monster, monsterList)),
          h("label", { class: "check" }, task, " On a slayer task (slayer helm counts)"),
          dpsCard,
        ),
        h(
          "div",
          { class: "card" },
          h("h2", {}, "Best setup for your budget"),
          h("p", { class: "hint" }, "Fills every slot as well as the budget allows, starting from what you wear. Damage only: bring defence the fight needs."),
          h("div", { class: "row", style: { marginTop: "10px", flexWrap: "wrap" } }, styleSeg, h("span", { class: "muted" }, "Budget"), budget, findUpgrades),
          upgradesBox,
        ),
      ),
    ),
  );
  loadGear();
  refreshDps();
  ctx.onPrices = () => upgradesBox.childElementCount && loadUpgrades();
  return page;

  function pickMonster(name) {
    monster.value = name;
    monsterList.hidden = true;
    state.monster = name;
    upgradesBox.replaceChildren();
    refreshDps();
  }

  async function loadGear() {
    try {
      drawSlots(await api.gearGet());
    } catch (err) {
      slotsCard.replaceChildren(h("div", { class: "empty" }, h("p", {}, String(err))));
    }
  }

  function drawSlots(view) {
    const bySlot = Object.fromEntries(view.slots);
    const rows = SLOT_ORDER.map((slot) => slotRow(slot, bySlot[slot]));
    const t = view.totals;
    const sign = (n) => (n > 0 ? `+${n}` : `${n}`);
    slotsCard.replaceChildren(
      h("h2", {}, "What you wear"),
      h("div", { class: "slot-list" }, rows),
      h(
        "p",
        { class: "hint", style: { marginTop: "12px" } },
        `Melee ${sign(t.stab)}/${sign(t.slash)}/${sign(t.crush)} · Str ${sign(t.strength)} · Ranged ${sign(t.ranged)} (str ${sign(t.rangedStrength)}) · Magic ${sign(t.magic)} (${t.magicDamage}% dmg)`,
      ),
      unknownLevels(view) ?? "",
      assumptions(view),
    );
  }

  function unknownLevels(view) {
    const skills = [...new Set([...view.unknownLevels, ...Object.keys(view.enteredLevels)])];
    if (!skills.length) return null;
    return h(
      "div",
      { class: "banner", style: { marginTop: "14px", display: "block" } },
      h("p", { style: { margin: "0 0 8px" } }, "The hiscores don't know these levels, so enter them for an accurate DPS:"),
      h(
        "div",
        { class: "row", style: { flexWrap: "wrap", gap: "8px 16px" } },
        skills.map((skill) => {
          const input = h("input", { class: "input level-input", type: "number", min: 1, max: 99, value: view.enteredLevels[skill] ?? "", placeholder: "?" });
          input.addEventListener("change", async () => {
            const n = Number(input.value);
            await api.setLevel(skill, n >= 1 && n <= 99 ? n : null);
            refreshDps();
          });
          return h("label", { class: "check" }, skill, input);
        }),
      ),
    );
  }

  function slotRow(slot, item) {
    if (state.editing === slot) {
      const input = h("input", { class: "input", placeholder: `Search ${SLOT_LABEL[slot].toLowerCase()} items`, autocomplete: "off" });
      const list = h("ul", { class: "suggestions" });
      let t;
      input.addEventListener("input", () => {
        clearTimeout(t);
        t = setTimeout(async () => {
          const names = await api.gearSearch(slot, input.value).catch(() => []);
          list.replaceChildren(...names.map((n) => h("li", { onmousedown: (e) => (e.preventDefault(), choose(n)) }, n)));
        }, 120);
      });
      input.addEventListener("keydown", (e) => {
        if (e.key === "Escape") cancel();
        if ((e.key === "Enter" || e.key === "Tab") && list.firstChild) {
          e.preventDefault();
          choose(list.firstChild.textContent);
        }
      });
      input.addEventListener("blur", () => setTimeout(cancel, 150));
      queueMicrotask(() => input.focus());
      return h("div", { class: "slot-row editing" }, h("span", { class: "slot-name" }, SLOT_LABEL[slot]), h("div", { class: "search grow" }, input, list));

      async function choose(name) {
        await api.gearSet(slot, name);
        state.editing = null;
        await loadGear();
        refreshDps();
      }
      function cancel() {
        if (state.editing !== slot) return;
        state.editing = null;
        loadGear();
      }
    }
    return h(
      "div",
      { class: "slot-row" },
      h("span", { class: "slot-name" }, SLOT_LABEL[slot]),
      h(
        "button",
        {
          class: `slot-item ${item ? "" : "unset"}`,
          onclick: () => {
            state.editing = slot;
            loadGear();
          },
        },
        item ? item.name : "Empty",
      ),
      item &&
        h(
          "button",
          {
            class: "btn ghost icon slot-clear",
            title: "Take off",
            onclick: async () => {
              await api.gearSet(slot, null);
              await loadGear();
              refreshDps();
            },
          },
          icon(icons.cross),
        ),
    );
  }

  function assumptions(view) {
    const pot = h("div", { class: "segmented" });
    const drawPot = () =>
      pot.replaceChildren(
        ...[
          ["No potions", "none"],
          ["Regular", "regular"],
          ["Super", "super"],
        ].map(([label, v]) =>
          h(
            "button",
            {
              class: view.potion === v ? "active" : "",
              onclick: async () => {
                view.potion = v;
                drawPot();
                await api.combatSettings(v, view.unlockedPrayers);
                refreshDps();
              },
            },
            label,
          ),
        ),
      );
    drawPot();
    const prayer = (key, label) => {
      const box = h("input", { type: "checkbox", checked: view.unlockedPrayers.includes(key) });
      box.addEventListener("change", async () => {
        view.unlockedPrayers = box.checked ? [...view.unlockedPrayers, key] : view.unlockedPrayers.filter((p) => p !== key);
        await api.combatSettings(view.potion, view.unlockedPrayers);
        refreshDps();
      });
      return h("label", { class: "check" }, box, ` ${label}`);
    };
    return h(
      "div",
      { class: "gear-assume" },
      h("div", { class: "stat-label" }, "Boosts"),
      pot,
      h("div", { class: "row", style: { flexWrap: "wrap", gap: "4px 14px", marginTop: "8px" } }, prayer("rigour", "Rigour"), prayer("augury", "Augury"), prayer("deadeye", "Deadeye"), prayer("mystic-vigour", "Mystic Vigour")),
      h("p", { class: "hint" }, "Prayers you've unlocked with scrolls. Others are picked from your Prayer level."),
    );
  }

  async function refreshDps() {
    if (!state.monster) return;
    dpsCard.style.opacity = "0.55";
    try {
      const v = await api.gearDps(state.monster, state.onTask);
      const best = v.styles[0];
      if (!best) {
        dpsCard.replaceChildren(h("p", { class: "hint" }, "Add a weapon to see your DPS."));
        return;
      }
      const label = v.monster.version ? `${v.monster.name} (${v.monster.version})` : v.monster.name;
      const parts = [
        h("div", { class: "gear-dps-head" }, h("span", { class: "muted" }, label), h("span", { class: "faint" }, `${fmt.n(v.monster.hitpoints)} HP`)),
        h("div", { class: "dps-big num" }, best.dps.toFixed(2), h("small", {}, " DPS")),
        h(
          "div",
          { class: "facts" },
          h("span", {}, "Max hit ", h("b", { class: "num" }, best.maxHit)),
          h("span", {}, "Accuracy ", h("b", { class: "num" }, `${(best.hitChance * 100).toFixed(1)}%`)),
          h("span", {}, "Kill ", h("b", { class: "num" }, `${Math.round(best.secondsToKill)} s`)),
          h("span", {}, "Style ", h("b", {}, best.spell ? `${best.style.name} (${best.spell})` : `${best.style.name} (${best.style.attackType})`)),
        ),
        best.effects.length ? h("p", { class: "hint" }, `Applied: ${best.effects.join(", ")}.`) : null,
        h("p", { class: "hint" }, `Assuming ${v.assuming}.`),
        ...v.notes.map((n) => h("p", { class: "hint" }, n)),
      ];
      dpsCard.replaceChildren(...parts.filter(Boolean));
    } catch (err) {
      dpsCard.replaceChildren(h("p", { class: "error-text" }, String(err)));
    } finally {
      dpsCard.style.opacity = "";
    }
  }

  async function loadUpgrades() {
    const parsed = parseGp(budget.value);
    if (parsed != null) state.budget = parsed;
    upgradesBox.replaceChildren(h("div", { class: "skeleton", style: { height: "160px", marginTop: "12px" } }));
    try {
      const v = await api.gearBestSetup(state.monster, state.budget, state.onTask, state.style);
      const s = v.setup;
      if (!state.style) {
        state.style = s.class;
        drawStyle();
      }
      if (!s.changes.length) {
        upgradesBox.replaceChildren(h("p", { class: "hint", style: { marginTop: "12px" } }, "Nothing in that budget improves on what you wear for this style."));
        return;
      }
      const wear = h("button", { class: "btn" }, "Wear this setup");
      wear.addEventListener("click", () =>
        busy(wear, async () => {
          for (const c of s.changes) await api.gearSet(c.slot, c.item.name);
          await loadGear();
          refreshDps();
          upgradesBox.replaceChildren(h("p", { class: "hint", style: { marginTop: "12px" } }, "Saved as your gear."));
        }),
      );
      const style = s.bestStyle ? `${s.bestStyle.style.name}${s.bestStyle.spell ? ` (${s.bestStyle.spell})` : ""}` : "";
      upgradesBox.replaceChildren(
        h(
          "div",
          { class: "setup-summary" },
          h("div", {}, h("div", { class: "stat-label" }, "DPS"), h("div", { class: "stat-value num" }, `${s.dpsBefore.toFixed(2)} → ${s.dpsAfter.toFixed(2)}`)),
          h("div", {}, h("div", { class: "stat-label" }, "Costs"), h("div", { class: "stat-value num" }, `${fmt.compact(Math.round(Math.max(0, s.netCost)))} gp`)),
          h("div", {}, h("div", { class: "stat-label" }, "Style"), h("div", { class: "stat-value" }, style)),
        ),
        h(
          "div",
          { class: "upgrade-list" },
          s.changes.map((c) =>
            h(
              "div",
              { class: "upgrade" },
              h(
                "div",
                { class: "grow" },
                h("div", { class: "upgrade-name" }, c.item.name, h("span", { class: "badge neutral" }, capSlot(c.slot))),
                h(
                  "div",
                  { class: "hint" },
                  `${fmt.compact(Math.round(c.buyPrice))} gp`,
                  c.slot === "ammo" ? " for 500" : "",
                  c.replaces ? ` · replaces ${c.replaces}${c.resale > 0 ? ` (sells ${fmt.compact(Math.round(c.resale))})` : ""}` : "",
                  c.requirementsUnstated ? " · no wear requirements listed" : c.requirements.some((r) => r.state !== "met") ? " · some requirements unknown" : "",
                ),
              ),
              h("div", { class: "upgrade-gain num" }, `+${c.dpsGain.toFixed(2)}`, h("small", {}, " DPS")),
            ),
          ),
        ),
        h("div", { class: "row", style: { justifyContent: "space-between", marginTop: "12px" } }, h("p", { class: "hint", style: { margin: 0 } }, "Each item's DPS is what you'd lose without it. Requirements come from the wiki's item descriptions; check before buying."), wear),
      );
    } catch (err) {
      upgradesBox.replaceChildren(h("p", { class: "error-text" }, String(err)));
    }
  }
}

const capSlot = (s) => s[0].toUpperCase() + s.slice(1);

/** "20m", "500k", "1,000,000" -> number. */
function parseGp(text) {
  const t = String(text).trim().toLowerCase().replace(/[, _]/g, "").replace(/gp$/, "");
  const m = t.match(/^(\d+(?:\.\d+)?)([kmb]?)$/);
  if (!m) return null;
  return Number(m[1]) * { "": 1, k: 1e3, m: 1e6, b: 1e9 }[m[2]];
}
