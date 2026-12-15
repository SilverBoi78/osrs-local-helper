// ChatGPT: the chat's default AI. "Sign in with ChatGPT" lets a Plus or Pro
// plan answer with a frontier model; the wording follows OpenAI's Sign in
// with ChatGPT guidelines. A local model is the experimental alternative.

import { api } from "../api.js";
import { busy, h, icon, toast } from "../dom.js";
import { icons } from "../icons.js";

const USAGE_URL = "https://chatgpt.com/settings/usage";

export const PRIVACY = "Your questions and account stats are sent to OpenAI. Everything else stays on this computer.";

/** Keep the sidebar and chat in step with the sign-in. */
export function syncChatgpt(ctx, status) {
  ctx.info.chatgptSignedIn = !!status.signedIn;
  ctx.info.chatgptModel = status.model ?? null;
  if (status.active) ctx.info.chatProvider = "chatgpt";
  ctx.updateSidebar?.();
}

/**
 * The "Continue with ChatGPT" button and a line under it for progress and
 * errors. `onDone` gets the new status once the sign-in finishes.
 */
export function signInButton(ctx, { onDone, block = false } = {}) {
  const btn = h("button", { class: `btn chatgpt${block ? " block" : ""}`, type: "button" }, "Continue with ChatGPT");
  const hint = h("p", { class: "hint sign-in-hint" });
  btn.addEventListener("click", () =>
    busy(btn, async () => {
      hint.textContent = "Finish signing in in your browser…";
      try {
        const next = await api.chatgptSignIn();
        syncChatgpt(ctx, next);
        hint.textContent = next.signedIn && !next.planUsage ? "Plan usage wasn't allowed. Try again and allow it." : "";
        onDone?.(next);
      } catch (err) {
        hint.textContent = String(err);
      }
    }),
  );
  return h("div", { class: "sign-in" }, btn, hint);
}

/** Settings: the ChatGPT account, its model, and the experimental local model. */
export function aiCard(ctx, experimental) {
  const body = h("div", {}, h("div", { class: "skeleton", style: { height: "64px" } }));
  const card = h(
    "div",
    { class: "card" },
    h("div", { class: "card-head" }, h("h2", {}, "AI chat"), h("span", { class: "badge neutral" }, "ChatGPT Plus or Pro")),
    h("p", { class: "lead" }, `Ask about your account in plain words. ${PRIVACY}`),
    body,
    experimental({ onSwitch: load }),
  );
  load();
  return card;

  async function load() {
    try {
      draw(await api.chatgptStatus());
    } catch (err) {
      body.replaceChildren(h("p", { class: "error-text" }, String(err)));
    }
  }

  function draw(status) {
    syncChatgpt(ctx, status);
    if (!status.signedIn) {
      body.replaceChildren(signInButton(ctx, { onDone: (next) => (draw(next), next.active && toast("ChatGPT connected")) }));
      return;
    }

    const rows = [
      h(
        "div",
        { class: "account-row" },
        h("span", { class: "account-mark" }, icon(icons.check)),
        h("div", { class: "grow" }, h("div", { class: "strong" }, "Connected to ChatGPT"), h("p", { class: "hint" }, status.email ?? "ChatGPT account")),
        h("button", { class: "btn ghost", type: "button", onclick: () => api.openUrl(USAGE_URL) }, "Usage", icon(icons.external)),
        signOutButton(),
      ),
    ];
    if (!status.planUsage) {
      rows.push(
        h(
          "div",
          { class: "notice warn" },
          icon(icons.alert),
          h(
            "div",
            { class: "grow" },
            h("div", { class: "notice-title" }, "Plan usage wasn't allowed"),
            h("p", {}, "Sign out and sign in again, and allow this app to use your ChatGPT plan."),
          ),
        ),
      );
    } else {
      rows.push(modelRow(status));
      if (!status.active) {
        const back = h("button", { class: "btn primary", type: "button" }, "Use ChatGPT");
        back.addEventListener("click", () =>
          busy(back, async () => {
            await api.setChatProvider("chatgpt", status.model);
            ctx.info.chatProvider = "chatgpt";
            toast("The chat uses ChatGPT again");
            load();
          }),
        );
        rows.push(
          h(
            "div",
            { class: "notice" },
            icon(icons.cpu),
            h("div", { class: "grow" }, h("div", { class: "notice-title" }, "The chat is trying your local model"), h("p", {}, "Switch back any time.")),
            back,
          ),
        );
      }
    }
    body.replaceChildren(...rows);
  }

  function modelRow(status) {
    const pick = h("select", { class: "select", "aria-label": "ChatGPT model" });
    const fill = (models) => {
      const list = models.length ? models : status.model ? [{ slug: status.model, displayName: status.model }] : [];
      pick.replaceChildren(...list.map((m) => h("option", { value: m.slug, selected: m.slug === status.model }, m.displayName)));
    };
    fill([]);
    api.chatgptModels().then(fill, () => {});
    pick.addEventListener("change", async () => {
      await api.setChatProvider(status.active ? "chatgpt" : "local", pick.value);
      toast("Model changed");
      load();
    });
    return h(
      "div",
      { class: "setting-row" },
      h("div", {}, h("div", {}, "Model"), h("p", { class: "hint" }, "The newest one is usually best.")),
      pick,
    );
  }

  function signOutButton() {
    const btn = h("button", { class: "btn ghost", type: "button" }, "Sign out");
    btn.addEventListener("click", () =>
      busy(btn, async () => {
        try {
          const out = await api.chatgptSignOut();
          toast(out.revoked ? "Signed out of ChatGPT" : "Signed out here. To be sure, disconnect the app in ChatGPT settings.");
        } catch (err) {
          toast(String(err));
        }
        load();
      }),
    );
    return btn;
  }
}
