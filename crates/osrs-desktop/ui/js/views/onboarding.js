import { api } from "../api.js";
import { h, busy } from "../dom.js";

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
    let chosen = null;
    const body = h("div", {}, h("div", { class: "skeleton", style: { height: "56px" } }));
    const finish = h("button", { class: "btn primary block" }, "Finish");
    finish.addEventListener("click", async () => {
      if (chosen) await api.setModel(chosen.baseUrl, chosen.model);
      await ctx.start();
    });

    frame(
      2,
      h("h1", {}, `Hi, ${ctx.player.name}`),
      h(
        "p",
        { class: "lead" },
        "Optionally, connect a local AI model to chat about your account. Everything else works without one.",
      ),
      body,
      h("div", { style: { marginTop: "18px" } }, finish),
    );

    api.detectModels().then(
      (servers) => {
        const options = servers.flatMap((s) => s.models.map((model) => ({ ...s, model })));
        if (!options.length) {
          body.replaceChildren(
            h(
              "p",
              { class: "muted", style: { margin: 0 } },
              servers.length
                ? `${servers[0].label} is running but has no models yet. You can add one later in Settings.`
                : "No model server found. That's fine — you can set up Ollama, LM Studio or llama.cpp any time and connect it in Settings.",
            ),
          );
          return;
        }
        chosen = options[0];
        const rows = options.slice(0, 5).map((opt, i) => {
          const radio = h("input", { type: "radio", name: "model", checked: i === 0 });
          const row = h(
            "label",
            { class: `option ${i === 0 ? "selected" : ""}` },
            radio,
            h("div", {}, h("div", {}, opt.model), h("div", { class: "hint" }, opt.label)),
          );
          radio.addEventListener("change", () => {
            chosen = opt;
            rows.forEach((r) => r.classList.remove("selected"));
            row.classList.add("selected");
          });
          return row;
        });
        body.replaceChildren(...rows);
      },
      () => body.replaceChildren(h("p", { class: "muted" }, "Couldn't check for model servers.")),
    );
  }
}
