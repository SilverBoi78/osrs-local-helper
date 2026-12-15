import { api } from "../api.js";
import { ago, busy, h, icon } from "../dom.js";
import { icons } from "../icons.js";
import { aiSetup } from "./ai-setup.js";
import { PRIVACY, signInButton } from "./chatgpt.js";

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

  // Step 3: connect ChatGPT for the chat, or skip. A local model is an
  // experimental alternative, folded away.
  function stepModel() {
    const finish = h("button", { class: "btn block ghost-border" }, "Skip for now");
    finish.addEventListener("click", () => ctx.start());
    const ready = () => {
      finish.textContent = "Finish";
      finish.classList.add("primary");
    };
    const connect = h("div");
    const drawConnect = (status) => {
      if (status?.signedIn && status.planUsage) {
        connect.replaceChildren(
          h("div", { class: "notice good" }, icon(icons.check), h("div", { class: "grow" }, h("div", { class: "notice-title" }, "ChatGPT connected"), h("p", {}, status.email ?? "You're all set."))),
        );
        ready();
      } else {
        connect.replaceChildren(signInButton(ctx, { block: true, onDone: drawConnect }));
      }
    };
    drawConnect(null);
    api.chatgptStatus().then(drawConnect, () => {});

    const local = h(
      "details",
      { class: "experimental compact" },
      h("summary", {}, icon(icons.chevron), h("span", { class: "grow" }, "Use a local model instead"), h("span", { class: "badge warn" }, "Experimental")),
      h("div", { class: "experimental-body" }),
    );
    local.addEventListener("toggle", () => {
      const body = local.querySelector(".experimental-body");
      if (!local.open || body.childElementCount) return;
      body.append(
        h("p", { class: "hint", style: { marginBottom: "12px" } }, "Runs on your computer, with no guarantee of quality: local models can be slow and get things wrong."),
        aiSetup(ctx, { onChange: ready }),
      );
    });

    frame(
      3,
      h("h1", {}, "Chat about your account"),
      h(
        "p",
        { class: "lead" },
        "Ask in plain words and get answers from your stats, live prices and the wiki. Connect your ChatGPT Plus or Pro plan to turn it on. Everything else works without it.",
      ),
      connect,
      h("p", { class: "hint", style: { marginTop: "10px" } }, PRIVACY),
      h("div", { style: { marginTop: "18px" } }, finish),
      local,
      h("p", { class: "fineprint", style: { marginTop: "12px" } }, "You can change this any time in Settings."),
    );
  }
}
