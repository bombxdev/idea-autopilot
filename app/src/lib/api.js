import { invoke as tauriInvoke, convertFileSrc } from "@tauri-apps/api/core";
import { fmtTime } from "./datefmt.svelte.js";
import { listen as tauriListen } from "@tauri-apps/api/event";
import { mockInvoke } from "./mock.js";
import { ui } from "./uilang.svelte.js";
import { locale } from "./i18n.js";

// outside Tauri (plain browser preview) fall back to sample data
const inTauri = typeof window !== "undefined" && !!window.__TAURI_INTERNALS__;
const invoke = inTauri ? tauriInvoke : mockInvoke;
const listen = inTauri ? tauriListen : async () => () => {};

/** A file of a picture / video job as a URL the window can show and stream (asset protocol, ISSUE-194). The preview
 *  in a plain browser gets sample URLs from the mock instead. */
export const fileSrc = (path) => (!path ? "" : inTauri ? convertFileSrc(path) : path);

/** a narrated step (not the AI talking): old "›" lines or emoji-led lines except 💬 */
export const isStep = (l) => l.startsWith("›") || (/^\p{Extended_Pictographic}/u.test(l) && !l.startsWith("💬"));

export const api = {
  state: () => invoke("get_state"),
  ideas: () => invoke("list_ideas"),
  addIdea: (text, attachments = [], ai = null, scope = null, media = null) => invoke("add_idea", { text, scope, media, attachments: attachments.length ? attachments : null, ai: ai && (ai.account || ai.model || ai.effort || ai.team) ? { account: ai.account || "", model: ai.model || "", effort: ai.effort || "", skills: [], team: ai.team || "" } : null }),
  ideaScopeSet: (id, scope) => invoke("idea_scope_set", { id, scope }),
  ideaTeamSet: (id, team) => invoke("idea_team_set", { id, team }),
  ideaAiSet: (id, account, model, effort, backups) => invoke("idea_ai_set", { id, account: account || null, model: model || null, effort: effort || null, backups: backups ?? null }),
  idea: (id) => invoke("get_idea", { id }),
  answer: (id, answer) => invoke("answer_question", { id, answer }),
  action: (id, action, text, attachments = []) => invoke("idea_action", { id, action, text: text ?? null, attachments: attachments.length ? attachments : null }),
  reorder: (ids) => invoke("reorder", { ids }),
  setPaused: (paused) => invoke("set_paused", { paused }),
  pauseAll: () => invoke("pause_all"),
  resumeAll: () => invoke("resume_all"),
  shelfDismiss: () => invoke("shelf_dismiss"),
  setTurbo: (hours) => invoke("set_turbo", { hours }),
  setFullMode: (on) => invoke("set_full_mode", { on }),
  stopCurrent: () => invoke("stop_current"),
  refreshUsage: () => invoke("refresh_usage"),
  reports: (days) => invoke("get_reports", { days }),
  exportCsv: () => invoke("export_csv"),
  usageRuns: (from, to) => invoke("usage_runs", { from, to }),
  saveExport: (name, data) => invoke("save_export", { name, data }),
  digest: () => invoke("get_digest"),
  makeDigest: () => invoke("make_digest"),
  events: (hours) => invoke("get_events", { hours }),
  calendar: (days) => invoke("get_calendar", { days }),
  listDays: () => invoke("list_days"),
  setDay: (date, kind, note) => invoke("set_day", { date, kind, note: note ?? null }),
  settings: () => invoke("get_settings"),
  setSetting: (key, value) => invoke("set_setting", { key, value }),
  library: (q) => invoke("library", { q: q ?? null }),
  openFolder: (id) => invoke("open_folder", { id }),
  openReportLink: (id, href) => invoke("open_report_link", { id, href }),
  ideaRounds: (id) => invoke("idea_rounds", { id }),
  // translating English content side by side (ISSUE-174)
  ctStatus: () => invoke("ct_status"),
  ctCached: (text) => invoke("ct_cached", { text }),
  ctTranslate: (text) => invoke("ct_translate", { text }),
  runPrototype: (id) => invoke("run_prototype", { id }),
  hideCapture: () => invoke("hide_capture"),
  exportBrain: () => invoke("export_brain"),
  activity: (days) => invoke("get_activity", { days }),
  policy: () => invoke("get_policy"),
  remote: (id, on) => invoke("idea_remote", { id, on }),
  sessionRevive: (id) => invoke("session_revive", { id }),
  sessionCutIn: (id) => invoke("session_cut_in", { id }),
  codexThread: (id) => invoke("codex_thread", { id }),
  ask: (id, text, attachments = [], ai = null, replace = false) => invoke("idea_ask", { id, text, attachments: attachments.length ? attachments : null, ai, replace }),
  ideaLanguages: (id) => invoke("idea_languages", { id }),
  handoff: (id, agent, text, attachments = [], ai = null) => invoke("idea_handoff", { id, agent, text, attachments: attachments.length ? attachments : null, ai }),
  sessionsOverview: () => invoke("sessions_overview"),
  sessionClose: (id, summarize) => invoke("session_close", { id, summarize }),
  sessionCloseAll: (summarize) => invoke("session_close_all", { summarize }),
  skillsSlash: () => invoke("skills_slash_list"),
  hold: (id, on) => invoke("idea_hold", { id, on }),
  runLog: (runId) => invoke("get_run_log", { runId }),
  providers: () => invoke("get_providers"),
  about: () => invoke("get_about"),
  editIdea: (id, text) => invoke("edit_idea", { id, text }),
  switchCopy: () => invoke("switch_copy"),
  testProvider: (provider) => invoke("test_provider", { provider: provider ?? null }),
  syncStatus: () => invoke("sync_status"),
  phoneLink: () => invoke("phone_link"),
  phoneLinkReset: () => invoke("phone_link_reset"),
  takeover: () => invoke("takeover"),
  showMain: (idea) => invoke("show_main", { idea: idea ?? null }),
  skills: () => invoke("skills_list"),
  mcpList: () => invoke("mcp_list"),
  mcpLocal: () => invoke("mcp_local"),
  mcpImport: (id) => invoke("mcp_import", { id }),
  mcpSearch: (query) => invoke("mcp_search", { query }),
  mcpPopular: () => invoke("mcp_popular"),
  roles: () => invoke("roles_list"),
  teams: () => invoke("teams_list"),
  teamSave: (team) => invoke("team_save", { team }),
  teamDelete: (slug) => invoke("team_delete", { slug }),
  teamPreset: (key) => invoke("team_preset", { key }),
  teamGenerate: (chat) => invoke("team_generate", { chat }),
  teamBuilderGet: () => invoke("team_builder_get"),
  teamBuilderSet: (settings) => invoke("team_builder_set", { settings }),
  teamGenerateSave: (proposal) => invoke("team_generate_save", { proposal }),
  teamSuggest: (text) => invoke("team_suggest", { text }),
  teamExport: (slug, withPersona, save) => invoke("team_export", { slug, withPersona, save }),
  teamCheckText: (text) => invoke("team_check_text", { text }),
  teamImportText: (text, accept) => invoke("team_import_text", { text, accept }),
  ideaTeamParts: (id) => invoke("idea_team_parts", { id }),
  roleSave: (role) => invoke("role_save", { role }),
  // characters that play team roles (ISSUE-172)
  personas: () => invoke("personas_list"),
  personaSave: (persona) => invoke("persona_save", { persona }),
  personaDelete: (slug) => invoke("persona_delete", { slug }),
  personaPreset: (slug) => invoke("persona_preset", { slug }),
  personaExport: (slug, saveFile) => invoke("persona_export", { slug, saveFile }),
  personaImport: (text, accept) => invoke("persona_import", { text, accept }),
  roleDelete: (slug) => invoke("role_delete", { slug }),
  roleExport: (slug, withPersona, save) => invoke("role_export", { slug, withPersona, save }),
  roleCheckText: (text) => invoke("role_check_text", { text }),
  roleImportText: (text, accept) => invoke("role_import_text", { text, accept }),
  rolesShopSearch: (query, sort) => invoke("roles_shop_search", { query, sort }),
  rolesShopBrowse: (repo) => invoke("roles_shop_browse", { repo }),
  rolesShopPreview: (repo, commit, path) => invoke("roles_shop_preview", { repo, commit, path }),
  rolesShopInstall: (repo, commit, path, sha256, accept) => invoke("roles_shop_install", { repo, commit, path, sha256, accept }),
  mcpInstall: (name, kind, index, values) => invoke("mcp_install", { name, kind, index, values }),
  mcpSet: (id, field, value) => invoke("mcp_set", { id, field, value }),
  mcpRemove: (id) => invoke("mcp_remove", { id }),
  skillRead: (slug) => invoke("skills_read", { slug }),
  skillSet: (slug, field, value) => invoke("skills_set", { slug, field, value }),
  skillDelete: (slug) => invoke("skills_delete", { slug }),
  skillAddLocal: (text, acceptWarnings) => invoke("skills_add_local", { text, acceptWarnings }),
  // attachments: a pasted/picked file goes up as raw bytes (name in a header); a dragged file goes by path
  attachStage: async (file) => invoke("attach_stage", new Uint8Array(await file.arrayBuffer()), { headers: { "x-name": encodeURIComponent(file.name || "file") } }),
  attachStagePath: (path) => invoke("attach_stage_path", { path }),
  attachUnstage: (token) => invoke("attach_unstage", { token }),
  attachInfo: () => invoke("attach_info"),
  attachList: (id) => invoke("attach_list", { id }),
  attachPreview: (id, name) => invoke("attach_preview", { id, name }),
  attachDelete: (id, name) => invoke("attach_delete", { id, name }),
  accounts: () => invoke("accounts_list"),
  accountAdd: (o) => invoke("account_add", { vendor: o.vendor, id: o.id ?? null, isolated: !!o.isolated, auth: o.auth ?? null, key: o.key ?? null, baseUrl: o.base_url ?? null, model: o.model ?? null }),
  accountSetKey: (id, key, baseUrl = null) => invoke("account_set_key", { id, key, baseUrl }),
  accountClearKey: (id) => invoke("account_clear_key", { id }),
  accountModels: (id) => invoke("account_models", { id }),
  modelCheckNow: (account, models = null) => invoke("model_check_now", { account, models }),
  accountTest: (id) => invoke("account_test", { id }),
  cliInstallCommand: (kind) => invoke("cli_install_command", { kind }),
  cliInstallStart: (kind, registry = null) => invoke("cli_install_start", { kind, registry }),
  cliInstallStatus: () => invoke("cli_install_status"),
  cliUpdates: () => invoke("cli_updates"),
  cliUpdatesCheck: () => invoke("cli_updates_check"),
  cliUpdateStart: (kinds, registry = null) => invoke("cli_update_start", { kinds, registry }),
  mediaStatus: () => invoke("media_status"),
  mediaKey: (id, key) => invoke("media_key", { id, key }),
  mediaTest: (prompt) => invoke("media_test", { prompt }),
  accountOwnerUseSet: (id, mine) => invoke("account_owner_use_set", { id, mine }),
  accountReserveSet: (id, pct) => invoke("account_reserve_set", { id, pct }),
  superStatus: () => invoke("super_status"),
  superAct: (id, action) => invoke("super_act", { id, action }),
  mediaChoices: (team = "") => invoke("media_choices", { team }),
  mediaHistory: (id) => invoke("media_history", { id }),
  mediaList: (id) => invoke("media_list", { id }),
  mediaGallery: () => invoke("media_gallery"),
  mediaDelete: (id, name) => invoke("media_delete", { id, name }),
  mediaAdopt: (id, kind) => invoke("media_adopt", { id, kind }),
  // the story-video steps (ISSUE-262): storyboard view, approve, change in one line, auto-approve
  filmFlow: (id) => invoke("film_flow", { id }),
  filmApprove: (id) => invoke("film_flow_approve", { id }),
  filmChange: (id, text) => invoke("film_flow_change", { id, text }),
  filmAuto: (on) => invoke("film_flow_auto", { on }),
  ideaImage: (id, path) => invoke("idea_image", { id, path }),
  videoAddonStatus: () => invoke("video_addon_status"),
  videoAddonInstall: (part) => invoke("video_addon_install", { part }),
  videoAddonRemove: (part) => invoke("video_addon_remove", { part }),
  docsAddonStatus: () => invoke("docs_addon_status"),
  docsAddonSet: (on) => invoke("docs_addon_set", { on }),
  accountOmniDupOk: (id, ok) => invoke("account_omni_dup_ok", { id, ok }),
  accountUpdate: (id, patch) => invoke("account_update", { id, label: patch.label ?? null, enabled: patch.enabled ?? null, model: patch.model ?? null, effort: patch.effort ?? null }),
  accountRemove: (id) => invoke("account_remove", { id }),
  accountLogin: (id) => invoke("account_login", { id }),
  accountMove: (id, dir) => invoke("account_move", { id, dir }),
  accountsSeries: (days = 7) => invoke("accounts_series", { days }),
  uiDict: (lang) => invoke("ui_dict", { lang }),
  uiTranslateStart: (lang) => invoke("ui_translate_start", { lang }),
  updateStatus: (refresh = false) => invoke("update_status", { refresh }),
  updateApply: () => invoke("update_apply"),
  modelEconomics: () => invoke("model_economics"),
  powerSetIdea: (id, on) => invoke("power_set_idea", { id, on }),
  skillCheck: (text) => invoke("skills_check_text", { text }),
  skillDeepCheck: (text) => invoke("skills_deep_check", { text }),
  skillspectorStatus: (refresh = false) => invoke("skillspector_status", { refresh }),
  skillspectorInstall: () => invoke("skillspector_install"),
  skillspectorRescan: () => invoke("skillspector_rescan"),
  shopSearch: (query, sort = "popular") => invoke("skills_shop_search", { query, sort }),
  shopBrowse: (repo) => invoke("skills_shop_browse", { repo }),
  shopResolve: (url) => invoke("skills_shop_resolve", { url }),
  shopPreview: (repo, commit, path) => invoke("skills_shop_preview", { repo, commit, path }),
  shopInstall: (repo, commit, path, sha256, bundle, acceptWarnings) => invoke("skills_shop_install", { repo, commit, path, sha256, bundle, acceptWarnings }),
};

export { listen };

export const INTENTS = {
  money: { label: "หารายได้", icon: "coin", color: "amber" },
  experiment: { label: "ทดลอง", icon: "flask", color: "blue" },
  learn: { label: "อยากเข้าใจ", icon: "book", color: "purple" },
  tool: { label: "ใช้เอง", icon: "wrench", color: "teal" },
  sell: { label: "ต่อยอดขาย", icon: "rocket", color: "pink" },
};

export function intentMeta(key) {
  return INTENTS[key] ?? { label: key, icon: "sparkle", color: "blue" };
}

export const STATUS = {
  inbox: { label: "รอตีความ", color: "blue" },
  active: { label: "กำลังทำ", color: "teal" },
  ready: { label: "พร้อมใช้", color: "teal" },
  done: { label: "เสร็จแล้ว", color: "purple" },
  failed: { label: "ติดปัญหา", color: "red" },
  archived: { label: "เก็บแล้ว", color: "blue" },
};

export function ago(ts) {
  if (!ts) return "";
  const s = Math.floor(Date.now() / 1000 - ts);
  if (s < 60) return "เมื่อกี้";
  if (s < 3600) return `${Math.floor(s / 60)} นาทีที่แล้ว`;
  if (s < 86400) return `${Math.floor(s / 3600)} ชม.ที่แล้ว`;
  return `${Math.floor(s / 86400)} วันที่แล้ว`;
}

export function clock(ts) {
  if (!ts) return "—";
  const d = new Date(ts * 1000);
  const day = d.toLocaleDateString(locale(ui.lang), { weekday: "short" });
  return `${day} ${fmtTime(d)}`;
}

// ---- day dividers for time lists (chat feed, run history): ISSUE-075 ----
const dayKey = (ts) => {
  const d = new Date(ts * 1000);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
};
/** "วันนี้" / "เมื่อวาน" / "พ. 11 พ.ย." (with the year when it is not this year) */
export function dayName(ts) {
  const d = new Date(ts * 1000);
  const now = new Date();
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  const same = (a, b) => a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
  const full = d.toLocaleDateString(locale(ui.lang), { weekday: "short", day: "numeric", month: "short", ...(d.getFullYear() !== now.getFullYear() ? { year: "numeric" } : {}) });
  if (same(d, now)) return `วันนี้ · ${full}`;
  if (same(d, y)) return `เมื่อวาน · ${full}`;
  return full;
}
/** The day label to show above item i of a time-ordered list, or "" when it is the same day as the one before.
 *  A list that is all today gets no label at all (nothing to tell apart). */
export function dayBreak(list, i, tsOf = (x) => x.ts) {
  const ts = tsOf(list[i]);
  if (!ts) return "";
  if (i === 0) {
    const allToday = list.every((x) => !tsOf(x) || dayKey(tsOf(x)) === dayKey(Date.now() / 1000));
    return allToday ? "" : dayName(ts);
  }
  const prev = tsOf(list[i - 1]);
  return prev && dayKey(prev) === dayKey(ts) ? "" : dayName(ts);
}
/** "14:05" */
/** A picture tokens (ISSUE-211): 12.3k or 1.2M, else the reason there is no number (tokens_note). */
export function picTokens(m) {
  const n = Number(m?.tokens) || 0;
  if (n > 0) return n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${(n / 1e3).toFixed(1)}k` : String(n);
  return m?.tokens_note || "";
}

export function hm(ts) {
  return ts ? fmtTime(ts) : "—";
}

export function pct(v, d = 0) {
  return v == null ? "—" : `${Number(v).toFixed(d)}%`;
}

// effort levels as Claude Code names them (xhigh = "Extra"), with a short hint (ISSUE-097)
export const EFFORT_NAME = { low: "Low", medium: "Medium", high: "High", xhigh: "Extra", max: "Max" };
export const EFFORT_HINT = { medium: "แนะนำ", max: "ใช้โควต้า 3.5× ขึ้นไป" };
export const effortName = (e) => EFFORT_NAME[e] ?? e;
export const effortOption = (e) => `${effortName(e)}${EFFORT_HINT[e] ? ` · ${EFFORT_HINT[e]}` : ""}`;
