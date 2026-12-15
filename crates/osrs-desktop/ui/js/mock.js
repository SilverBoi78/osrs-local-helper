// Sample data for working on the UI in a plain browser. Never used in the app.

const now = () => Math.floor(Date.now() / 1000);
const skillNames = [
  ["Attack", "combat", 78], ["Hitpoints", "combat", 80], ["Mining", "gathering", 72],
  ["Strength", "combat", 82], ["Agility", "support", 64], ["Smithing", "artisan", 70],
  ["Defence", "combat", 75], ["Herblore", "artisan", 61], ["Fishing", "gathering", 76],
  ["Ranged", "combat", 85], ["Thieving", "support", 68], ["Cooking", "artisan", 80],
  ["Prayer", "combat", 70], ["Crafting", "artisan", 73], ["Firemaking", "artisan", 75],
  ["Magic", "combat", 87], ["Fletching", "artisan", 80], ["Woodcutting", "gathering", 77],
  ["Runecraft", "artisan", 55], ["Slayer", "support", 79], ["Farming", "gathering", 74],
  ["Construction", "artisan", 66], ["Hunter", "gathering", 63], ["Sailing", "support", null],
];
let state = { player: null, endpoint: null, model: null, provider: "chatgpt" };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const items = [
  { id: 4151, name: "Abyssal whip", members: true },
  { id: 561, name: "Nature rune", members: false },
  { id: 11832, name: "Bandos chestplate", members: true },
  { id: 2, name: "Steel cannonball", members: true },
  { id: 314, name: "Feather", members: false },
];

function player(name) {
  return {
    name,
    combat: { value: 104, exact: true },
    totalLevel: 1735,
    totalXp: 38_420_115,
    skills: skillNames.map(([n, category, level]) => ({
      name: n,
      category,
      level,
      xp: level ? Math.round(13_034_431 / 2 ** ((99 - level) / 7)) : null,
      rank: level ? 400_000 - level * 2_000 : null,
      progress: level ? ((level * 37) % 100) / 100 : null,
      xpToNext: level ? 12_000 + level * 300 : null,
    })),
    activities: [
      { name: "Clue Scrolls (all)", score: 142, rank: 210_331 },
      { name: "Clue Scrolls (hard)", score: 61, rank: 150_220 },
      { name: "Barrows Chests", score: 312, rank: 98_120 },
      { name: "Vorkath", score: 88, rank: 120_004 },
      { name: "Zulrah", score: 254, rank: 64_008 },
      { name: "TzTok-Jad", score: 2, rank: 220_500 },
    ],
    fetchedAt: now() - 120,
    origin: "cache",
  };
}

function sampleMoney() {
  const method = (id, name, gp, intensity, why) => ({
    method: { id, name, wiki: "https://oldschool.runescape.wiki/", category: "Skilling", members: true, intensity,
      how: id === "tan-red" ? "Buy red dragonhides, pay a tanner 20 gp each to turn them into leather (Ellis in Al Kharid is one), and sell the leather. An energy potion now and then keeps you running." : null,
      actionsPerHour: 3500, action: "hides", requires: [], recommended: [], input: [], output: [], source: "curated" },
    status: "available", requirements: [], recommended: [], missingPrices: [], warnings: [], nearly: null, why,
    each: id === "tan-red"
      ? [
          { item: "Red dragonhide", kind: "buy", quantity: 1, price: 2097, tax: 0, total: -2097 },
          { item: "Coins", kind: "fee", quantity: 20, price: 1, tax: 0, total: -20 },
          { item: "Energy potion(4)", kind: "buy", quantity: 0.0385, price: 260, tax: 0, total: -10 },
          { item: "Red dragon leather", kind: "sell", quantity: 1, price: 2470, tax: 49, total: 2421 },
        ]
      : [],
    profit: { gpPerHour: gp, revenuePerHour: gp * 1.4, taxPerHour: gp * 0.02, costPerHour: gp * 0.38 },
  });
  return {
    player: state.player, members: true, wikisyncSyncedAt: null, pricesFetchedAt: now() - 60, pricesOrigin: "cache",
    curatedMethods: 38, wikiMethods: 0, wikiFetchedAt: null,
    report: {
      available: [
        method("blood", "Crafting blood runes", 3076232, "high", "you have 77 Runecraft"),
        method("tan-red", "Tanning red dragonhide", 1039201, "low", "no requirements"),
        method("yew", "Stringing yew longbows", 554184, "moderate", "you have 70 Fletching"),
      ],
      unconfirmed: [], nearly: [], considered: 38, unprofitable: 1, noPrice: 0,
    },
  };
}

export async function mock(cmd, args = {}) {
  await wait(250);
  switch (cmd) {
    case "app_info":
      return {
        version: "0.1.1", playerName: state.player, members: true, modelEndpoint: state.endpoint, model: state.model,
        chatProvider: state.provider, chatgptSignedIn: !!state.chatgpt, chatgptModel: state.chatgpt?.model ?? null,
        configPath: "~/.config/osrs-local-helper/config.toml", dataDir: "~/.local/share/osrs-local-helper",
      };
    case "set_player":
      state.player = args.name.trim();
      return player(state.player);
    case "get_player":
      return state.player ? player(state.player) : null;
    case "search_items": {
      const q = args.query.toLowerCase();
      return items.filter((i) => i.name.toLowerCase().includes(q));
    }
    case "item_price": {
      const item = items.find((i) => i.id === args.id);
      return {
        ...item, examine: "A weapon from the Abyss.", wikiUrl: "https://oldschool.runescape.wiki/",
        buy: 1_402_311, buyTime: now() - 60, sell: 1_381_000, sellTime: now() - 140,
        margin: -6_735, tax: 28_046, hourVolume: 1_288, hourAvgBuy: 1_399_870, hourAvgSell: 1_384_120, buyLimit: 70, highAlch: 72_000,
        fetchedAt: now() - 30, origin: "network",
      };
    }
    case "detect_models":
      await wait(500);
      return [{ kind: "ollama", label: "Ollama", baseUrl: "http://localhost:11434/v1", models: ["qwen3:8b", "llama3.1:8b"] }];
    case "chatgpt_status":
      return state.chatgpt ?? { signedIn: false, email: null, planUsage: false, active: false, model: null };
    case "chatgpt_sign_in":
      await wait(1500);
      state.chatgpt = { signedIn: true, email: "player@example.com", planUsage: true, active: true, model: "gpt-6.2-sol" };
      state.provider = "chatgpt";
      return state.chatgpt;
    case "chatgpt_models":
      return [{ slug: "gpt-6.2-sol", displayName: "GPT-6.2 Sol" }, { slug: "gpt-6.1-sol", displayName: "GPT-6.1 Sol" }];
    case "chatgpt_sign_out":
      state.chatgpt = null;
      return { revoked: true };
    case "set_chat_provider":
      state.provider = args.provider === "chatgpt" ? "chatgpt" : "local";
      if (state.chatgpt) {
        state.chatgpt.active = args.provider === "chatgpt";
        if (args.model) state.chatgpt.model = args.model;
      }
      return null;
    case "find_runners":
      return [{ kind: "ollama", label: "Ollama", baseUrl: "http://localhost:11434/v1" }];
    case "start_runner":
      await wait(1500);
      return null;
    case "set_start_runner":
      state.startRunner = args.on;
      return null;
    case "set_model":
      state.endpoint = args.endpoint; state.model = args.model; state.provider = "local";
      if (state.chatgpt) state.chatgpt.active = false;
      return null;
    case "clear_cache":
      return null;
    case "ai_recommendation": {
      const models = [
        { name: "Qwen3 4B", ollama: "qwen3:4b", lmstudio: "qwen/qwen3-4b", downloadGb: 2.5, minMemoryGb: 4, note: "Small and quick." },
        { name: "Qwen3 8B", ollama: "qwen3:8b", lmstudio: "qwen/qwen3-8b", downloadGb: 5.2, minMemoryGb: 7, note: "A good balance for 8 GB graphics cards." },
        { name: "Qwen3 14B", ollama: "qwen3:14b", lmstudio: "qwen/qwen3-14b", downloadGb: 9.3, minMemoryGb: 12, note: "Smarter answers for 12-16 GB graphics cards." },
      ];
      return {
        hardware: { summary: "AMD Radeon RX 9070 XT with 16 GB", accelerator: "dedicated-gpu", budgetGb: 16, ramGb: 32, gpus: [] },
        model: models[2],
        alternatives: models,
      };
    }
    case "money_report":
      return window.__MOCK_MONEY__ ?? sampleMoney();
    case "wiki_guides_info":
      return { count: 653, fetchedAt: now() - 3600 };
    case "update_wiki_guides":
      return { count: 653, fetchedAt: now() };
    case "set_members":
      return null;
    case "download_model": {
      const total = 9_300_000_000;
      for (let i = 0; i <= 10; i++) {
        await wait(150);
        args.onProgress?.({ status: i === 10 ? "Done" : "Downloading", completed: (total * i) / 10, total, done: i === 10 });
      }
      state.endpoint = args.baseUrl; state.model = args.model;
      return null;
    }
    case "gear_get": {
      const item = (name, slot) => ({ name, slot, twoHanded: false, bonuses: {}, speed: null, category: null });
      return {
        slots: [["head", item("Helm of Neitiznot", "head")], ["cape", item("Fire cape", "cape")], ["neck", item("Amulet of glory", "neck")], ["ammo", null], ["weapon", item("Abyssal whip", "weapon")], ["body", item("Fighter torso", "body")], ["shield", item("Dragon defender", "shield")], ["legs", item("Dragon platelegs", "legs")], ["hands", item("Barrows gloves", "hands")], ["feet", item("Dragon boots", "feet")], ["ring", item("Berserker ring", "ring")]],
        totals: { stab: 48, slash: 129, crush: 46, magic: -50, ranged: 9, strength: 125, rangedStrength: 0, magicDamage: 0, prayer: 9 },
        unknownItems: [], potion: "super", unlockedPrayers: [], unknownLevels: [], enteredLevels: {},
      };
    }
    case "gear_search":
      return ["Abyssal tentacle", "Abyssal whip", "Abyssal bludgeon"];
    case "gear_set":
    case "combat_settings":
      return null;
    case "monster_search":
      return ["Vorkath", "Abyssal demon"].filter((n) => n.toLowerCase().includes(args.query.toLowerCase()));
    case "gear_dps":
      return {
        monster: { name: args.monster, version: "Post-quest", hitpoints: 750 },
        styles: [{ style: { name: "Lash", attackType: "slash", stance: "controlled" }, spell: null, maxHit: 35, attackRoll: 1, defenceRoll: 1, hitChance: 0.42, speed: 4, dps: 3.1, secondsToKill: 242, effects: [] }],
        assuming: "Ultimate Strength + Incredible Reflexes, Eagle Eye, Mystic Might; super combat / ranging / magic potions", notes: [],
      };
    case "gear_best_setup": {
      const c = (slot, name, price, gain, replaces = null) => ({ slot, item: { name, slot }, buyPrice: price, replaces, resale: 0, requirements: [], requirementsUnstated: false, dpsGain: gain });
      return {
        monster: { name: args.monster }, budget: args.budget, buffs: "", notes: [],
        setup: {
          class: args.style ?? "ranged", netCost: 1960000, dpsBefore: 0, dpsAfter: 4.01,
          bestStyle: { style: { name: "Rapid" }, spell: null },
          changes: [c("weapon", "Rune knife", 84, 4.01), c("shield", "Odium ward", 1880000, 0.4), c("body", "Black d'hide body (t)", 18300, 0.22), c("legs", "Black d'hide chaps (t)", 22400, 0.11), c("neck", "Necklace of Fangs", 35900, 0.08)],
        },
      };
    }
    case "set_level":
      return null;
    case "gear_upgrades": {
      const u = (name, slot, net, gain, replaces) => ({ item: { name, slot }, replaces, netCost: net, dpsGain: gain, requirements: [], requirementsUnstated: false });
      return { upgrades: [u("Brimstone ring", "ring", -2240000, 0.04, ["Berserker ring"]), u("Amulet of fury", "neck", 2100000, 0.15, ["Amulet of glory"]), u("Ghrazi rapier", "weapon", 18700000, 0.59, ["Abyssal whip"])], budget: args.budget };
    }
    case "training_plan":
      return samplePlan(args);
    case "goals_list": {
      const W = "https://oldschool.runescape.wiki/w/";
      const base = { next: null, train: null, boss: null, wiki: null, manual: false };
      return [
        { ...base, id: 1, goal: { kind: "level", skill: "Fishing", level: 80 }, label: "80 Fishing", done: false, fraction: 0.62, detail: "Level 76 · 712,330 XP to go", train: { skill: "Fishing", level: 80 } },
        { ...base, id: 4, goal: { kind: "boss", boss: "Vorkath" }, label: "Kill Vorkath", done: false, fraction: null, detail: "No kills on the hiscores yet", next: "Still needed: Dragon Slayer II.", train: { skill: "Ranged", level: 85 }, boss: { id: "vorkath", name: "Vorkath", monster: "Vorkath", verdict: "not-yet" }, wiki: `${W}Vorkath/Strategies` },
        { ...base, id: 2, goal: { kind: "boss", boss: "TzTok-Jad" }, label: "Fire cape (TzTok-Jad)", done: false, fraction: null, detail: "No kills on the hiscores yet", next: "Read the guide before you go.", wiki: `${W}TzHaar_Fight_Cave/Strategies` },
        { ...base, id: 3, goal: { kind: "quest", quest: "Recipe for Disaster" }, label: "Barrows gloves (Recipe for Disaster)", done: false, fraction: null, detail: "Turn on WikiSync in RuneLite and the app checks it for you", wiki: `${W}Recipe_for_Disaster`, manual: true },
        { ...base, id: 5, goal: { kind: "custom", text: "Get a dragon pickaxe", done: true }, label: "Get a dragon pickaxe", done: true, fraction: null, detail: "", manual: true },
      ];
    }
    case "goal_add":
    case "goal_set_done":
    case "goal_remove":
    case "note_add":
    case "note_approve":
    case "note_remove":
      return null;
    case "progress":
      return { days: 7, since: now() - 6 * 86400, snapshots: 14, gains: { total: 1240000, skills: [["Fishing", 420000], ["Slayer", 310000], ["Ranged", 280000], ["Hitpoints", 120000]], levels: [["Fishing", 2], ["Slayer", 1]] } };
    case "notes_list":
      return [{ id: 1, text: "Doesn't like Agility", approved: true }, { id: 2, text: "Plays on mobile", approved: false }];
    case "bosses_readiness": {
      const b = (id, name, verdict, gaps, missing = [], unconfirmed = []) => ({
        readiness: { boss: { id, name, wiki: "https://oldschool.runescape.wiki/", monster: name, notes: ["Needs antifire and anti-venom."] }, style: "ranged", verdict, missing, unconfirmed, checkYourself: [], levelGaps: gaps, levelsShort: 0, kills: null },
        dps: null,
      });
      return [
        b("scurrius", "Scurrius", "ready", []),
        b("vorkath", "Vorkath", "not-yet", [{ skill: "Ranged", have: 75, recommended: 85 }, { skill: "Prayer", have: 52, recommended: 70 }], ["Dragon Slayer II (finish Dragon Slayer II)"]),
        b("king-black-dragon", "King Black Dragon", "almost", [{ skill: "Ranged", have: 75, recommended: 80 }]),
        b("zulrah", "Zulrah", "almost", [], [], ["Regicide (turn on WikiSync to check quests)"]),
      ];
    }
    case "account_check":
      return { accountType: "normal", accountLabel: "Normal account", likelyMember: true, members: true, wikisyncSyncedAt: null };
    case "training_report":
      return sampleTraining(args);
    case "chat_status":
      if (state.provider === "local") return { ready: true, model: "google/gemma-4-e4b", server: "LM Studio", problem: null, provider: "local" };
      return state.chatgpt
        ? { ready: true, model: state.chatgpt.model, server: "ChatGPT plan", problem: null, provider: "chatgpt" }
        : { ready: false, model: null, server: null, problem: "Connect your ChatGPT account to start chatting.", provider: "chatgpt" };
    case "chat_reset":
      return null;
    case "chat_send":
      return mockChat(args);
    default:
      throw new Error(`mock: unknown command ${cmd}`);
  }
}

async function mockChat({ text, onEvent }) {
  if (text.startsWith("/")) {
    return {
      answer: "**Available now**\n- [Crafting blood runes](https://oldschool.runescape.wiki/w/Money_making_guide/Crafting_blood_runes) **3.08M/hr** · you have 77 Runecraft\n- [Tanning red dragonhide](https://oldschool.runescape.wiki/w/Money_making_guide/Tanning_red_dragonhide) **1.04M/hr** · no requirements\n\nPrices updated 1 min ago.",
      tools: [], ungrounded: [], failure: null, model: null, slash: true,
    };
  }
  onEvent?.({ kind: "thinking" });
  await wait(400);
  onEvent?.({ kind: "toolStart", id: "c1", name: "money_methods", arguments: {} });
  await wait(700);
  onEvent?.({ kind: "toolEnd", id: "c1", name: "money_methods", ok: true, summary: "24 methods · best: Crafting blood runes 3.08M/hr" });
  const answer =
    "Your best money maker right now is **Crafting blood runes** at about **3.08M GP/hr**, since you have 77 Runecraft.\n\n" +
    "A couple of other good options:\n- **Tanning red dragonhide**: 1.04M/hr, no requirements, low effort\n- **Stringing yew longbows**: 554K/hr\n\n" +
    "Guide: https://oldschool.runescape.wiki/w/Money_making_guide/Crafting_blood_runes";
  let sent = "";
  for (const word of answer.split(/(?<= )/)) {
    await wait(25);
    sent += word;
    onEvent?.({ kind: "text", text: word });
  }
  return { answer: sent, tools: [], ungrounded: [], failure: null, model: "google/gemma-4-e4b", slash: false, pendingNotes: /agility/i.test(text) ? [{ id: 9, text: "Doesn't like Agility", approved: false }] : [] };
}

function sampleTraining({ skill, goal }) {
  const opt = (name, sk, level, gpPerXp, gpHr, xpHr, extra = {}) => ({
    name, wiki: "https://oldschool.runescape.wiki/", skill: sk, level, xpPerAction: 75,
    materials: [{ item: "Yew longbow (u)", quantity: 1, price: 171, offerPrice: 162, buyLimit: 18000 }, { item: "Bow string", quantity: 1, price: 120, offerPrice: 118, buyLimit: 18000 }],
    product: { item: name, quantity: 1, price: 530, offerPrice: 548, buyLimit: 18000 },
    costPerAction: 291, revenuePerAction: 520, profitPerAction: gpPerXp * 75, offerProfitPerAction: gpPerXp * 75 + 40, gpPerXp,
    actionsPerHour: xpHr / 75, limitedBy: null, xpPerHour: xpHr, gpPerHour: gpHr,
    productTradedLastHour: 65614, tools: [], facility: null, alsoNeeds: [], warnings: [], missing: null, ...extra,
  });
  let options = [
    opt("Yew longbow", "Fletching", 70, 3.1, 404093, 131250),
    opt("Toadflax", "Herblore", 30, 13.8, 358053, 26000, { limitedBy: "GE buy limit" }),
    opt("Steel cannonball", "Smithing", 35, 14.5, 254635, 17573, { facility: "Furnace", tools: ["Ammo mould"] }),
    opt("Bow string", "Crafting", 10, 7.5, 181892, 24231, { facility: "Spinning wheel" }),
    opt("Yew longbow (u)", "Fletching", 70, 0.9, 109150, 120297, { tools: ["Knife"] }),
  ];
  if (skill) options = options.filter((o) => o.skill === skill);
  if (goal === "xp") options.sort((a, b) => b.xpPerHour - a.xpPerHour);
  return {
    player: state.player, members: true, skill, level: skill ? 70 : null, pricesFetchedAt: now() - 90, pricesOrigin: "cache",
    recipes: 3793, recipesFetchedAt: now() - 3600,
    report: {
      options,
      unlocksSoon: skill && skill !== "Fletching" ? [] : [opt("Magic shortbow (u)", "Fletching", 80, 1.2, 150000, 140000, { missing: "2 more Fletching levels" })],
      considered: 40, notTradeable: 3, noMarket: 1, tooCostly: 5, unknownLevels: [],
    },
  };
}

function samplePlan({ skill, target }) {
  const m = (name, level, intensity, xp) => ({ name, level, intensity, rates: [[level, xp]], gpPerXp: 0, wiki: "https://oldschool.runescape.wiki/", note: null, source: "guide" });
  const teak = m("Cutting teak trees", 35, "low", 60000);
  const tick = m("2-tick woodcutting teaks", 35, "high", 160000);
  const seg = (method, from, to, hours) => ({ method, fromLevel: from, toLevel: to, xp: 1, hours, gp: 0 });
  const p = (goal, segments) => ({ goal, segments, totalXp: 12978782, hours: segments.reduce((a, s) => a + s.hours, 0), gp: 0, incomplete: false });
  return {
    player: state.player, skill, currentLevel: 44, currentXp: 56000, xpEstimated: false, targetLevel: target, xpNeeded: 12978782,
    fastest: p("fastest", [seg(tick, 44, 99, 66.0)]),
    cheapest: p("cheapest", [seg(tick, 44, 99, 66.0)]),
    afk: p("afk", [seg(teak, 44, 99, 152.7)]),
    unlocks: [],
    excluded: [{ name: "1.5-tick woodcutting teaks on Fossil Island", reason: "finish Bone Voyage first" }],
    methods: 3, pricesFetchedAt: now() - 60,
  };
}
