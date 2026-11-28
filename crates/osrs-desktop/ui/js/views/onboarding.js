import { api } from "../api.js";
import { ago, busy, h, icon } from "../dom.js";
import { icons } from "../icons.js";
import { aiSetup } from "./ai-setup.js";

const WIKISYNC_URL = "https://oldschool.runescape.wiki/w/RS:SYNC";

export function onboarding(ctx) {
  const root = h("div", { class: "onboarding" });
  const shell = h("div", { class: "welcome" });
  root.append(shell);
  stepName();
  return root;

  function frame(step, ...content) {
    shell.replaceChildren(
      h("div", { class: "card" }, h("img", { class: "welcome-logo", src: "logo.svg", alt: "" }), ...content),
      h("div", { class: "steps" }, [1, 2, 3].map((n) => h("span", { class: step === n ? "on" : "" }))),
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
            stepAccount();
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

  // Step 2: confirm what the app found, so suggestions fit the account.
  function stepAccount() {
    const body = h("div", { class: "account-check" }, h("div", { class: "skeleton", style: { height: "140px" } }));
    const next = h("button", { class: "btn primary block" }, "Continue");
    next.addEventListener("click", () => stepModel());
    const p = ctx.player;
    frame(
      2,
      h("h1", {}, `Hi, ${p.name}`),
      h("p", { class: "lead" }, `Combat ${p.combat.value} · total level ${p.totalLevel ?? "unknown"}. A couple of quick checks:`),
      body,
      h("div", { style: { marginTop: "18px" } }, next),
    );
    api.accountCheck().then(draw, () => body.replaceChildren());

    function draw(check) {
      if (!check) return body.replaceChildren();
      let members = check.likelyMember;
      // Save the guess straight away; the player can flip it.
      api.setMembers(members);
      const seg = h("div", { class: "segmented" });
      const drawSeg = () =>
        seg.replaceChildren(
          ...[
            ["Member", true],
            ["Free-to-play", false],
          ].map(([label, value]) =>
            h(
              "button",
              {
                class: members === value ? "active" : "",
                onclick: async () => {
                  members = value;
                  drawSeg();
                  await api.setMembers(value);
                  ctx.money = null;
                },
              },
              label,
            ),
          ),
        );
      drawSeg();

      const iron = check.accountType && check.accountType !== "normal";
      const sync = check.wikisyncSyncedAt;
      const rows = [
        h(
          "div",
          { class: "check-row" },
          h("div", {}, h("div", { class: "check-title" }, "Membership"), h("p", { class: "hint" }, check.likelyMember ? "You've trained members' skills, so we guessed member." : "Members' skills look untrained, so we guessed free-to-play.")),
          seg,
        ),
        iron &&
          h(
            "div",
            { class: "banner" },
            icon(icons.alert),
            h("span", { class: "grow" }, `This looks like ${/^[aeiou]/i.test(check.accountLabel) ? "an" : "a"} ${check.accountLabel.toLowerCase()} account. Only normal accounts are supported for now, so suggestions assume you can buy and sell on the Grand Exchange.`),
          ),
        h(
          "div",
          { class: "check-row" },
          h(
            "div",
            {},
            h("div", { class: "check-title" }, sync ? h("span", { class: "good" }, icon(icons.check), " WikiSync connected") : "Quests and diaries"),
            h(
              "p",
              { class: "hint" },
              sync
                ? `Your quests and diaries are known (synced ${ago(Date.parse(sync) / 1000)}), so quest-locked methods are checked.`
                : "The hiscores don't show quests. With the free WikiSync plugin in RuneLite, quest-locked methods can be checked instead of showing as “?”.",
            ),
          ),
          !sync && h("button", { class: "btn", onclick: () => api.openUrl(WIKISYNC_URL) }, "How", icon(icons.external)),
        ),
      ];
      body.replaceChildren(...rows.filter(Boolean));
    }
  }

  // Step 3: the optional AI model.
  function stepModel() {
    const ready = !!ctx.info?.model;
    const finish = h("button", { class: `btn block ${ready ? "primary" : ""}` }, ready ? "Finish" : "Skip for now");
    finish.addEventListener("click", () => ctx.start());
    const skip = h("p", { class: "fineprint", style: { marginTop: "12px" } }, "You can change this any time in Settings.");

    frame(
      3,
      h("h1", {}, "Local AI (optional)"),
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
