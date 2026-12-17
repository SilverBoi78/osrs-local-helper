// Ask: chat with ChatGPT (or an experimental local model). The model only
// picks tools and words the answer; every number comes from the engine.
// Slash commands skip the model.

import { api } from "../api.js";
import { h, icon } from "../dom.js";
import { icons } from "../icons.js";
import { markdown } from "../markdown.js";
import { idleRunner, startButton } from "./ai-setup.js";
import { signInButton } from "./chatgpt.js";

const SUGGESTIONS = [
  "What's the best money for me right now?",
  "Any AFK money makers?",
  "Can I do Vorkath yet?",
  "How much is a shark?",
];

// What each tool is doing, in words.
const TOOL_LABELS = {
  get_player: "Looked up stats",
  money_methods: "Ranked money makers",
  price_lookup: "Checked the GE",
  item_info: "Looked up the item",
  check_requirements: "Checked requirements",
  wiki_search: "Searched the wiki",
};

export function chat(ctx) {
  // The conversation survives switching screens.
  ctx.chat ??= { messages: [], status: null, busy: false };
  const state = ctx.chat;
  // The element parts of each message on screen, so a streaming reply is
  // patched in place. Rebuilding it on every word restarted its fade-in
  // animation, which made the text flicker.
  const views = new WeakMap();
  // Messages waiting for the next frame's patch.
  const queued = new Set();
  let frame = 0;

  const statusEl = h("div", { class: "chat-model" });
  const newChat = h(
    "button",
    { class: "btn ghost", title: "Start a new conversation", onclick: reset },
    icon(icons.plus),
    "New chat",
  );
  const log = h("div", { class: "chat-log selectable" });
  log.addEventListener("click", (e) => {
    const link = e.target.closest("a[data-href]");
    if (link) {
      e.preventDefault();
      api.openUrl(link.dataset.href);
    }
  });
  const scroller = h("div", { class: "chat-scroll" }, log);

  const input = h("textarea", {
    class: "chat-input",
    rows: 1,
    placeholder: "Ask about your account, prices or money making…",
    "aria-label": "Message",
  });
  const send = h("button", { class: "btn primary icon chat-send", title: "Send", "aria-label": "Send" }, icon(icons.arrowUp));
  const hint = h("p", { class: "chat-hint" }, "Enter to send · ", h("code", {}, "/help"), " for commands that work without the AI");
  const composer = h("form", { class: "chat-composer" }, h("div", { class: "chat-box" }, input, send), hint);

  input.addEventListener("input", grow);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      submit();
    }
  });
  composer.addEventListener("submit", (e) => {
    e.preventDefault();
    submit();
  });

  const page = h(
    "div",
    { class: "page chat-page" },
    h(
      "div",
      { class: "chat-head" },
      h("div", {}, h("h1", {}, "Ask"), statusEl),
      newChat,
    ),
    scroller,
    composer,
  );

  drawStatus();
  drawAll();
  refreshStatus();
  queueMicrotask(() => input.focus());
  return page;

  async function refreshStatus() {
    try {
      state.status = await api.chatStatus();
    } catch {
      state.status = { ready: false, problem: "Couldn't check for a model." };
    }
    drawStatus();
    if (!state.messages.length) drawAll();
  }

  function drawStatus() {
    const s = state.status;
    if (!s) {
      statusEl.replaceChildren(h("span", { class: "dot" }), "Looking for your model…");
    } else if (s.ready) {
      statusEl.replaceChildren(
        h("span", { class: "dot on" }),
        `${s.model} · ${s.server}`,
        s.provider === "local" && h("span", { class: "badge warn", title: "Local models come with no guarantee of quality" }, "Experimental"),
      );
    } else {
      statusEl.replaceChildren(h("span", { class: "dot" }), `${s.provider === "local" ? "No local model" : "ChatGPT not connected"} · slash commands still work`);
    }
    newChat.hidden = !state.messages.length;
  }

  function drawAll() {
    if (!state.messages.length) {
      log.replaceChildren(emptyState());
    } else {
      log.replaceChildren(...state.messages.map(messageEl));
    }
    newChat.hidden = !state.messages.length;
    scrollDown();
  }

  function emptyState() {
    const s = state.status;
    const noModel = s && !s.ready;
    const local = s?.provider === "local";
    const idle = noModel && local ? idleRunner(ctx) : null;
    let fix = null;
    if (noModel && !local) {
      fix = signInButton(ctx, { onDone: refreshStatus });
    } else if (idle) {
      fix = startButton(ctx, idle, { primary: false, onStarted: refreshStatus });
    } else if (noModel) {
      fix = h("button", { class: "btn", onclick: () => ctx.navigate("settings") }, "Settings");
    }
    return h(
      "div",
      { class: "chat-empty" },
      h("div", { class: "chat-empty-icon" }, icon(icons.chat)),
      h("h2", {}, "Ask anything about your account"),
      h(
        "p",
        {},
        "Answers use your stats, live GE prices and the wiki. Every number comes from the app, not the AI.",
      ),
      noModel
        ? h(
            "div",
            { class: "banner chat-connect" },
            icon(local ? icons.alert : icons.chat),
            h("div", { class: "grow" }, idle ? `${idle.label} is installed but not running.` : s.problem),
            fix,
          )
        : null,
      h(
        "div",
        { class: "chat-suggestions" },
        (noModel ? ["/money", "/money afk", "/price shark", "/player"] : SUGGESTIONS).map((text) =>
          h("button", { class: "chip", onclick: () => submit(text) }, text),
        ),
      ),
    );
  }

  function messageEl(m) {
    if (m.role === "user") {
      return h("div", { class: "msg user" }, h("div", { class: "bubble" }, m.text));
    }
    const view = {
      root: h("div", { class: "msg assistant" }),
      chips: h("div", { class: "tool-chips" }),
      body: h("div", { class: "msg-body" }),
      extras: h("div", { class: "msg-extras" }),
      chipEls: [],
      shown: null,
    };
    view.root.append(view.chips, view.body, view.extras);
    views.set(m, view);
    update(m);
    return view.root;
  }

  /** Bring an assistant message's element up to date, touching only what changed. */
  function update(m) {
    const view = views.get(m);
    if (!view) return;
    view.root.classList.toggle("error", !!m.error);

    // Tool chips: keep each chip's element, so finished ones don't animate again.
    view.chips.hidden = !m.tools.length;
    m.tools.forEach((t, i) => {
      const key = `${t.name}|${t.running}|${t.ok}|${t.summary ?? ""}`;
      let chip = view.chipEls[i];
      if (!chip) {
        chip = view.chipEls[i] = { el: h("span", { class: "tool-chip" }), key: null };
        view.chips.append(chip.el);
      }
      if (chip.key !== key) {
        chip.key = key;
        drawChip(chip.el, t);
      }
    });

    // Body: re-render the markdown only when the text changed.
    const shown = m.text ? `t:${m.stale ? 1 : 0}:${m.text}` : m.pending ? "typing" : "";
    if (view.shown !== shown) {
      view.shown = shown;
      view.body.classList.toggle("stale", !!(m.text && m.stale));
      if (m.text) view.body.innerHTML = markdown(m.text);
      else if (m.pending) view.body.replaceChildren(h("div", { class: "typing" }, h("span"), h("span"), h("span")));
      else view.body.replaceChildren();
    }

    if (!m.pending) view.extras.replaceChildren(...extras(m));
  }

  function extras(m) {
    return [
      m.ungrounded?.length
        ? h(
            "p",
            { class: "msg-note" },
            icon(icons.alert),
            `Double-check ${m.ungrounded.join(", ")}: no tool returned ${m.ungrounded.length > 1 ? "those numbers" : "that number"}.`,
          )
        : null,
      m.slash ? h("p", { class: "msg-note faint" }, "Answered without the AI model.") : null,
      ...(m.pendingNotes ?? []).map((n) => noteCard(m, n)),
      m.noteResult ? h("p", { class: "msg-note faint" }, m.noteResult) : null,
    ].filter(Boolean);
  }

  /** "Remember this?" with Save / No, for a note the model asked to keep. */
  function noteCard(m, n) {
    const done = (text) => {
      m.pendingNotes = m.pendingNotes.filter((x) => x.id !== n.id);
      m.noteResult = text;
      update(m);
    };
    return h(
      "div",
      { class: "note-card" },
      icon(icons.chat),
      h("span", { class: "grow" }, "Remember: ", h("b", {}, n.text), "?"),
      h("button", { class: "btn", onclick: async () => (await api.noteApprove(n.id), done("Saved to memory.")) }, "Save"),
      h("button", { class: "btn ghost", onclick: async () => (await api.noteRemove(n.id), done("Not saved.")) }, "No"),
    );
  }

  function drawChip(el, t) {
    const label = TOOL_LABELS[t.name] ?? t.name;
    const mark = t.running ? icon(icons.refresh, "spin") : icon(t.ok ? icons.check : icons.cross);
    el.className = `tool-chip${t.running ? " running" : ""}${t.ok === false ? " failed" : ""}`;
    el.title = t.summary || label;
    el.replaceChildren(
      mark,
      h("span", {}, label),
      ...(t.summary && !t.running ? [h("span", { class: "tool-detail" }, t.summary)] : []),
    );
  }

  /** Patch a message on the next frame: many streamed words become one repaint. */
  function schedule(m) {
    queued.add(m);
    frame ||= requestAnimationFrame(flush);
  }
  function flush() {
    frame = 0;
    const follow = nearBottom();
    for (const m of queued) update(m);
    queued.clear();
    if (follow) scroller.scrollTop = scroller.scrollHeight;
  }

  /** Only follow the answer down if the reader hasn't scrolled up to read. */
  function nearBottom() {
    return scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
  }

  function scrollDown() {
    requestAnimationFrame(() => {
      scroller.scrollTop = scroller.scrollHeight;
    });
  }

  function grow() {
    input.style.height = "auto";
    input.style.height = `${Math.min(input.scrollHeight, 160)}px`;
  }

  async function submit(text = input.value) {
    text = text.trim();
    if (!text || state.busy) return;
    if (text === "/clear") {
      input.value = "";
      return reset();
    }
    input.value = "";
    grow();
    state.busy = true;
    send.disabled = true;
    const first = !state.messages.length;
    const question = { role: "user", text };
    const answer = { role: "assistant", text: "", tools: [], pending: true };
    state.messages.push(question, answer);
    if (first) {
      drawAll();
    } else {
      // Add just the new pair, so earlier messages don't fade in again.
      log.append(messageEl(question), messageEl(answer));
      scrollDown();
    }

    try {
      const reply = await api.chatSend(text, (event) => {
        // A streamed word can land after the final reply; don't add it twice.
        if (!answer.pending) return;
        switch (event.kind) {
          case "text":
            if (answer.stale) {
              answer.text = "";
              answer.stale = false;
            }
            answer.text += event.text;
            break;
          case "clearText":
            // Leave the old text up, dimmed, until new text replaces it:
            // blanking it at once made the reply blink.
            if (answer.text) answer.stale = true;
            break;
          case "toolStart":
            answer.tools.push({ id: event.id, name: event.name, running: true });
            break;
          case "toolEnd": {
            const tool = answer.tools.find((t) => t.id === event.id && t.running);
            if (tool) Object.assign(tool, { running: false, ok: event.ok, summary: event.summary });
            else answer.tools.push({ id: event.id, name: event.name, ok: event.ok, summary: event.summary });
            break;
          }
          default:
            return;
        }
        schedule(answer);
      });
      answer.text = reply.answer;
      answer.ungrounded = reply.ungrounded;
      answer.slash = reply.slash;
      answer.pendingNotes = reply.pendingNotes ?? [];
    } catch (err) {
      answer.text = String(err);
      answer.error = true;
    } finally {
      answer.pending = false;
      answer.stale = false;
      for (const t of answer.tools) t.running = false;
      state.busy = false;
      send.disabled = false;
      schedule(answer);
      input.focus();
    }
  }

  async function reset() {
    if (state.busy) return;
    state.messages = [];
    await api.chatReset();
    drawAll();
    drawStatus();
    input.focus();
  }
}
