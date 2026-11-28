import { api } from "../api.js";
import { ago, busy, fmt, h, icon } from "../dom.js";
import { icons } from "../icons.js";

const quickPicks = ["Abyssal whip", "Nature rune", "Dragon bones", "Shark", "Zulrah's scales"];

export function prices(ctx) {
  const input = h("input", {
    class: "input",
    placeholder: "Search any tradeable item",
    autocomplete: "off",
    spellcheck: false,
    "aria-label": "Search items",
  });
  const list = h("ul", { class: "suggestions", role: "listbox", hidden: true });
  const result = h("div", { style: { marginTop: "20px" } });
  const quick = h(
    "div",
    { class: "quick" },
    h("span", { class: "hint" }, "Try"),
    quickPicks.map((name) => h("button", { class: "chip", onclick: () => pickByName(name) }, name)),
  );

  let hits = [];
  let active = -1;
  let timer;
  let seq = 0;

  input.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(suggest, 120);
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!hits.length) return;
      active = (active + (e.key === "ArrowDown" ? 1 : -1) + hits.length) % hits.length;
      drawList();
    } else if (e.key === "Enter") {
      const hit = hits[Math.max(active, 0)];
      if (hit) choose(hit.id);
    } else if (e.key === "Tab" && !list.hidden && hits.length) {
      // Tab completes the highlighted suggestion and shows it.
      e.preventDefault();
      choose(hits[Math.max(active, 0)].id);
    } else if (e.key === "Escape") {
      closeList();
    }
  });
  input.addEventListener("blur", () => setTimeout(closeList, 120));

  const page = h(
    "div",
    { class: "page" },
    h(
      "div",
      { class: "page-head" },
      h("h1", {}, "Prices"),
      h("p", {}, "Live Grand Exchange prices, straight from the OSRS Wiki."),
    ),
    h("div", { class: "search" }, icon(icons.search), input, list),
    quick,
    result,
  );

  if (ctx.lastItemId) show(ctx.lastItemId, false);
  ctx.onPrices = () => ctx.lastItemId && show(ctx.lastItemId, false);
  setTimeout(() => input.focus(), 50);
  return page;

  async function suggest() {
    const q = input.value.trim();
    const mine = ++seq;
    if (!q) return closeList();
    try {
      const found = await api.searchItems(q);
      if (mine !== seq) return;
      hits = found;
      active = hits.length ? 0 : -1;
      drawList();
    } catch (err) {
      showError(err);
    }
  }

  function drawList() {
    if (!hits.length) {
      list.replaceChildren(h("li", { class: "muted" }, "No matching items"));
    } else {
      list.replaceChildren(
        ...hits.map((hit, i) =>
          h(
            "li",
            {
              class: i === active ? "active" : "",
              role: "option",
              onmousedown: (e) => {
                e.preventDefault();
                choose(hit.id);
              },
            },
            h("span", {}, hit.name),
            hit.members && h("span", { class: "badge neutral" }, "Members"),
          ),
        ),
      );
    }
    list.hidden = false;
  }

  function closeList() {
    list.hidden = true;
  }

  async function pickByName(name) {
    input.value = name;
    const found = await api.searchItems(name).catch(showError);
    if (found?.length) choose(found[0].id);
  }

  function choose(id) {
    // Put the chosen item's full name in the box.
    const hit = hits.find((x) => x.id === id);
    if (hit) input.value = hit.name;
    closeList();
    hits = [];
    input.blur();
    show(id, false);
  }

  async function show(id, force) {
    ctx.lastItemId = id;
    quick.hidden = true;
    if (!result.firstChild) result.replaceChildren(h("div", { class: "skeleton", style: { height: "230px" } }));
    try {
      const item = await api.itemPrice(id, force);
      result.replaceChildren(card(item));
    } catch (err) {
      showError(err);
    }
  }

  function showError(err) {
    result.replaceChildren(
      h(
        "div",
        { class: "card empty" },
        icon(icons.cloudOff),
        h("h3", {}, "Couldn't load prices"),
        h("p", {}, String(err)),
      ),
    );
  }

  function card(item) {
    const refresh = h("button", { class: "btn ghost icon", title: "Refresh prices" }, icon(icons.refresh));
    refresh.addEventListener("click", () => busy(refresh, () => show(item.id, true)));

    const box = (label, value, note, cls = "") =>
      h(
        "div",
        {},
        h("div", { class: "stat-label" }, label),
        h("div", { class: `stat-value num ${cls}` }, value),
        h("div", { class: "stat-note" }, note),
      );
    const marginCls = item.margin == null ? "" : item.margin > 0 ? "good" : "bad";
    const avg = (v) => (v == null ? "" : `hour avg ${fmt.n(Math.round(v))}`);

    return h(
      "div",
      { class: "card" },
      h(
        "div",
        { class: "item-head" },
        h(
          "div",
          {},
          h("h2", { class: "selectable" }, item.name, item.members && h("span", { class: "badge" }, "Members")),
          item.examine && h("p", { class: "selectable" }, item.examine),
        ),
        h(
          "div",
          { class: "row" },
          refresh,
          h(
            "button",
            { class: "btn", onclick: () => api.openUrl(item.wikiUrl) },
            "Wiki",
            icon(icons.external),
          ),
        ),
      ),
      h(
        "div",
        { class: "stats" },
        box(
          "Instant buy",
          fmt.gp(item.buy),
          [item.buyTime ? `Last trade ${ago(item.buyTime)}` : "No recent trade", avg(item.hourAvgBuy)].filter(Boolean).join(" · "),
        ),
        box(
          "Instant sell",
          fmt.gp(item.sell),
          [item.sellTime ? `Last trade ${ago(item.sellTime)}` : "No recent trade", avg(item.hourAvgSell)].filter(Boolean).join(" · "),
        ),
        h(
          "div",
          { title: "Flipping: place a buy offer at the instant-sell price, then a sell offer at the instant-buy price. You keep the gap minus GE tax, if both offers fill." },
          h("div", { class: "stat-label" }, "Flip margin"),
          h("div", { class: `stat-value num ${marginCls}` }, fmt.signedGp(item.margin)),
          h(
            "div",
            { class: "stat-note" },
            item.buy != null && item.sell != null
              ? `Offer to buy at ${fmt.n(item.sell)}, sell at ${fmt.n(item.buy)}, after ${fmt.gp(item.tax)} tax`
              : "",
          ),
        ),
        box("Traded last hour", fmt.n(item.hourVolume), "Buys and sells"),
      ),
      h(
        "div",
        { class: "facts" },
        h("span", {}, "Buy limit ", h("b", { class: "num" }, item.buyLimit == null ? "unknown" : fmt.n(item.buyLimit)), " per 4 h"),
        h("span", {}, "High alch ", h("b", { class: "num" }, fmt.gp(item.highAlch))),
        h("span", { class: "faint" }, `Prices updated ${ago(item.fetchedAt)}`),
      ),
      item.origin === "stale" &&
        h("div", { class: "banner" }, icon(icons.cloudOff), `Offline: showing saved prices from ${ago(item.fetchedAt)}.`),
    );
  }
}
