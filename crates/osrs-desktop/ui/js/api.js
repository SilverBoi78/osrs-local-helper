// Thin wrapper over the Rust commands in src/commands.rs.
// Opened in a plain browser (no Tauri), it falls back to sample data so the
// UI can be worked on without building the app.

import { mock } from "./mock.js";

const tauri = window.__TAURI__;
const invoke = tauri ? (cmd, args) => tauri.core.invoke(cmd, args) : mock;

export const api = {
  appInfo: () => invoke("app_info"),
  setPlayer: (name) => invoke("set_player", { name }),
  getPlayer: (force = false) => invoke("get_player", { force }),
  searchItems: (query) => invoke("search_items", { query }),
  itemPrice: (id, force = false) => invoke("item_price", { id, force }),
  detectModels: () => invoke("detect_models"),
  setModel: (endpoint, model) => invoke("set_model", { endpoint, model }),
  findRunners: () => invoke("find_runners"),
  startRunner: (kind) => invoke("start_runner", { kind }),
  setStartRunner: (on) => invoke("set_start_runner", { on }),
  chatgptStatus: () => invoke("chatgpt_status"),
  chatgptSignIn: () => invoke("chatgpt_sign_in"),
  chatgptModels: () => invoke("chatgpt_models"),
  chatgptSignOut: () => invoke("chatgpt_sign_out"),
  setChatProvider: (provider, model) => invoke("set_chat_provider", { provider, model }),
  clearCache: () => invoke("clear_cache"),
  aiRecommendation: () => invoke("ai_recommendation"),
  moneyReport: (force = false, lowEffort = false) => invoke("money_report", { force, lowEffort }),
  wikiGuidesInfo: () => invoke("wiki_guides_info"),
  updateWikiGuides: () => invoke("update_wiki_guides"),
  setMembers: (members) => invoke("set_members", { members }),
  accountCheck: () => invoke("account_check"),
  trainingPlan: (skill, target) => invoke("training_plan", { skill, target }),
  gearGet: () => invoke("gear_get"),
  gearSearch: (slot, query) => invoke("gear_search", { slot, query }),
  gearSet: (slot, item) => invoke("gear_set", { slot, item }),
  combatSettings: (potion, unlockedPrayers) => invoke("combat_settings", { potion, unlockedPrayers }),
  monsterSearch: (query) => invoke("monster_search", { query }),
  gearDps: (monster, onTask) => invoke("gear_dps", { monster, onTask }),
  gearUpgrades: (monster, budget, onTask) => invoke("gear_upgrades", { monster, budget, onTask }),
  gearBestSetup: (monster, budget, onTask, style) => invoke("gear_best_setup", { monster, budget, onTask, style }),
  setLevel: (skill, level) => invoke("set_level", { skill, level }),
  goalsList: () => invoke("goals_list"),
  goalAdd: (goal) => invoke("goal_add", { goal }),
  goalSetDone: (id, done) => invoke("goal_set_done", { id, done }),
  goalRemove: (id) => invoke("goal_remove", { id }),
  progress: (days = 7) => invoke("progress", { days }),
  notesList: () => invoke("notes_list"),
  noteAdd: (text) => invoke("note_add", { text }),
  noteApprove: (id) => invoke("note_approve", { id }),
  noteRemove: (id) => invoke("note_remove", { id }),
  bossesReadiness: (boss = null, style = null) => invoke("bosses_readiness", { boss, style }),
  trainingReport: (skill, goal, maxLossPerXp, force = false) =>
    invoke("training_report", { skill, goal, maxLossPerXp, force }),
  /** Download a model; `onProgress` gets {status, completed, total, done}. */
  downloadModel: (baseUrl, kind, model, onProgress) => {
    if (!tauri) return invoke("download_model", { baseUrl, kind, model, onProgress });
    const channel = new tauri.core.Channel();
    channel.onmessage = onProgress;
    return invoke("download_model", { baseUrl, kind, model, onProgress: channel });
  },
  chatStatus: () => invoke("chat_status"),
  chatReset: () => invoke("chat_reset"),
  /** Send a chat message; `onEvent` gets streamed progress (see AgentEvent). */
  chatSend: (text, onEvent) => {
    if (!tauri) return invoke("chat_send", { text, onEvent });
    const channel = new tauri.core.Channel();
    channel.onmessage = onEvent;
    return invoke("chat_send", { text, onEvent: channel });
  },
  openUrl: (url) => (tauri ? tauri.opener.openUrl(url) : window.open(url, "_blank")),
};

export const isPreview = !tauri;
