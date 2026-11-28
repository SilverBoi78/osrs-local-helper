// Tiny DOM helpers: h() builds elements, format helpers keep numbers tidy.

export function h(tag, props = {}, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props ?? {})) {
    if (value == null || value === false) continue;
    if (key === "class") el.className = value;
    else if (key === "html") el.innerHTML = value;
    else if (key.startsWith("on")) el.addEventListener(key.slice(2).toLowerCase(), value);
    else if (key === "style" && typeof value === "object") Object.assign(el.style, value);
    else if (key in el && typeof value !== "string") el[key] = value;
    else el.setAttribute(key, value === true ? "" : value);
  }
  append(el, children);
  return el;
}

function append(el, children) {
  for (const child of children.flat(Infinity)) {
    if (child == null || child === false) continue;
    el.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
}

export function icon(svg, cls = "") {
  const tpl = document.createElement("template");
  tpl.innerHTML = svg.trim();
  const el = tpl.content.firstElementChild;
  el.setAttribute("aria-hidden", "true");
  if (cls) el.classList.add(...cls.split(" ").filter(Boolean));
  return el;
}

const whole = new Intl.NumberFormat();
const compact = new Intl.NumberFormat(undefined, { notation: "compact", maximumFractionDigits: 1 });

export const fmt = {
  n: (v) => (v == null ? "–" : whole.format(v)),
  compact: (v) => (v == null ? "–" : compact.format(v)),
  gp: (v) => (v == null ? "–" : `${whole.format(v)} gp`),
  signedGp: (v) => (v == null ? "–" : `${v > 0 ? "+" : ""}${whole.format(v)} gp`),
};

/** "just now", "5 min ago", "3 h ago", "2 days ago" from unix seconds. */
export function ago(unix) {
  if (!unix) return "";
  const s = Math.max(0, Math.floor(Date.now() / 1000 - unix));
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  const d = Math.floor(s / 86400);
  return d === 1 ? "1 day ago" : `${d} days ago`;
}

let toastTimer;
export function toast(text) {
  document.querySelector(".toast")?.remove();
  const el = h("div", { class: "toast", role: "status" }, text);
  document.body.append(el);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.remove(), 2400);
}

/** Put a button into a loading state while `work` runs. */
export async function busy(button, work) {
  button.disabled = true;
  button.classList.add("spin");
  try {
    return await work();
  } finally {
    button.disabled = false;
    button.classList.remove("spin");
  }
}

/** "6:42 PM" from unix seconds. */
export function clock(unix) {
  if (!unix) return "";
  return new Date(unix * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
}

/**
 * Track list positions between price updates. `prev` maps key -> index from
 * the last draw; returns key -> movement ("new", or places moved up when
 * positive), then remembers the new order.
 */
export function rankMoves(prev, keys) {
  const moves = new Map();
  if (prev.size) {
    keys.forEach((k, i) => {
      const before = prev.get(k);
      if (before == null) moves.set(k, "new");
      else if (before !== i) moves.set(k, before - i);
    });
  }
  prev.clear();
  keys.forEach((k, i) => prev.set(k, i));
  return moves;
}

/** A small ▲2 / ▼1 / new marker for a list row. */
export function moveBadge(move) {
  if (move == null) return null;
  if (move === "new") {
    return h("span", { class: "move new", title: "New in the list since the last price update" }, "new");
  }
  const up = move > 0;
  return h(
    "span",
    { class: `move ${up ? "up" : "down"}`, title: `${up ? "Up" : "Down"} ${Math.abs(move)} since the last price update` },
    `${up ? "▲" : "▼"}${Math.abs(move)}`,
  );
}
