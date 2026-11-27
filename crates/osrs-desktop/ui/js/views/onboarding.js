import { api } from "../api.js";
import { h, busy } from "../dom.js";
import { aiSetup } from "./ai-setup.js";

export function onboarding(ctx) {
  const root = h("div", { class: "onboarding" });
  const shell = h("div", { class: "welcome" });
  root.append(shell);
  stepName();
  return root;

  function frame(step, ...content) {
    shell.replaceChildren(
      h("div", { class: "card" }, h("img", { class: "welcome-logo", src: "logo.svg", alt: "" }), ...content),
      h("div", { class: "steps" }, h("span", { class: step === 1 ? "on" : "" }), h("span", { class: step === 2 ? "on" : "" })),
      h("p", { class: "fineprint" }, "Free and open source. Not affiliated with Jagex."),
    );
  }

  function stepName() {
    const input = h("input", {
      class: "input",
      id: "rsn",
      placeholder: "e.g. Zezima",
      maxlength: 12,
      autocomplete: "off",
      spellcheck: false,
    });
    const error = h("p", { class: "error-text" });
    const go = h("button", { class: "btn primary block", type: "submit" }, "Continue");
    const form = h(
      "form",
      {
        onsubmit: async (e) => {
          e.preventDefault();
          error.textContent = "";
          if (!input.value.trim()) return input.focus();
          try {
            ctx.player = await busy(go, () => api.setPlayer(input.value));
            stepModel();
          } catch (err) {
            error.textContent = String(err);
          }
        },
      },
      h("div", { class: "field" }, h("label", { for: "rsn" }, "Your RuneScape name"), input),
      go,
      error,
    );
    frame(
      1,
      h("h1", {}, "Welcome"),
      h("p", { class: "lead" }, "A helper that runs on your computer and gets to know your account. Let's find your stats."),
      form,
    );
    setTimeout(() => input.focus(), 50);
  }

  function stepModel() {
    const ready = !!ctx.info?.model;
    const finish = h("button", { class: `btn block ${ready ? "primary" : ""}` }, ready ? "Finish" : "Skip for now");
    finish.addEventListener("click", () => ctx.start());
    const skip = h("p", { class: "fineprint", style: { marginTop: "12px" } }, "You can change this any time in Settings.");

    frame(
      2,
      h("h1", {}, `Hi, ${ctx.player.name}`),
      h(
        "p",
        { class: "lead" },
        "Want to chat about your account? Pick a local AI model. It runs on your computer, and everything else works without one.",
      ),
      aiSetup(ctx, {
        onChange: () => {
          finish.textContent = "Finish";
          finish.classList.add("primary");
        },
      }),
      h("div", { style: { marginTop: "18px" } }, finish),
      skip,
    );
  }
}
