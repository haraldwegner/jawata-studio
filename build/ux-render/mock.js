// A stand-in for the Tauri backend, so the real frontend can be RENDERED without the app (and without
// touching the one installed on this machine). Fixtures mirror the installed 4.4.7 / engine 4.4.12 window.
// URL: mock.html?tab=Memory&open=1&scenario=attention
//   tab      the nav tab to click after load (Dashboard, Memory, Reporting, Seats, Settings, Help)
//   open     1 = open every <details> after load (to see what the folds hold)
//   scenario attention = the Reporting view with something wrong
//   scenario eclipse = the workspace list with Eclipse workspaces (running, not running, newer jawata)
//   scenario held = a newer engine was tried and not switched to (the Settings sentence)
//   scenario slowmemory = the store read never answers (the Memory wait text)
//   scenario deployed = the dashboard after a deploy, with the result his deploy of 2026-11-16 showed
//   scenario predeploy = the deploy panel open, before Deploy to selected is pressed
const q = new URLSearchParams(location.search);
const scenario = q.get("scenario") ?? "healthy";
const ws = ["javata-dev", "orb-strategy", "patterns"];
const projects = [];
const mk = (w, names) =>
  names.forEach((n) =>
    projects.push({ id: `${w}/${n}`, name: n, projectPath: `/work/${n}`, workspaceName: w }),
  );
mk("javata-dev", ["jawata-mcp", "javadoc-seat", "test-writer-seat", "architect-seat"]);
mk("orb-strategy", ["feed-client", "falcon", "alpaca-feed", "execsim-java", "massive-rest", "com-jats2-clicktrader", "com-jats2-gateways-gateway"]);
for (let i = 1; i <= 12; i++) mk("patterns", [`pattern-${i}`]);
const runtimeStatuses = Object.fromEntries(
  projects.map((p, i) => [
    p.id,
    {
      projectId: p.id, phase: "running", workspaceName: p.workspaceName, transport: "http", pid: 1182839 + (i % 3),
      workspaceDir: "/data/workspaces/" + p.workspaceName, logPath: "/tmp/x.log", runtimeLabel: "managed",
      resolvedJarPath: "/x.jar", serviceMode: "workspace", detail: "running - Live workspace runtime.",
    },
  ]),
);
const entry = (p) => ({ autoDetectedPath: p, manualOverridePath: null, effectivePath: p });
const settings = {
  version: 1, updatePolicy: "always", autoCheckForUpdates: true, manualFallbackJarPath: null, dataRoot: "/home/u/.cache/jawata-studio",
  globalRuntimeSource: { kind: "managed" }, useSystemTray: true, autostartOnBoot: false,
  mcpClientPaths: {
    cursor: entry("/home/u/.cursor/mcp.json"), claude: entry("/home/u/.claude.json"), codex: entry("/home/u/.codex/config.toml"),
    copilotCli: entry("/home/u/.copilot/mcp-config.json"), vscode: entry("/home/u/.config/Code/User/mcp.json"), antigravity: entry("/home/u/.gemini/antigravity/mcp_config.json"),
  },
  mcpMergeMode: "safeMerge", mcpBackupBeforeWrite: true,
  deployTargets: { cursor: true, claude: true, codex: true, copilotCli: true, vscode: true, antigravity: true },
  releaseRepo: "haraldwegner/jawata-mcp", autoSeedOnDeploy: true, experienceStoreMode: "shared", memoryRoots: [], backupRetention: 5,
  experienceBackupDepth: null, experienceStoriesDir: null,
};
const dashboard = {
  bootstrap: {
    configDir: "/home/u/.config/jawata-studio", stateDir: "/home/u/.local/state/jawata-studio", cacheDir: "/home/u/.cache/jawata-studio",
    projectsFile: "/home/u/.config/jawata-studio/projects.json", settingsFile: "/home/u/.config/jawata-studio/settings.json",
    runtimeStateFile: "x", defaultDataRoot: "/home/u/.cache/jawata-studio", logDir: "x", transport: "http", healthStrategy: "x",
  },
  settings,
  releaseStatus: scenario === "held"
    ? { kind: "updateHeld", latestVersion: "4.5.0", defaultVersion: "4.4.12", checkedAt: null, updateAvailable: false, detail: "kept the installed engine — 4.5.0 was downloaded and started once, and it differs from what this studio expects (the engine no longer offers: extract; new: wipe_disk); update the studio first" }
    : { kind: "ready", latestVersion: "4.4.12", defaultVersion: "4.4.12", checkedAt: null, updateAvailable: false, detail: "" },
  installedRuntime: { version: "4.4.12", installDir: "x", jarPath: "x", assetName: "x", installedAt: "x" },
  projects, runtimeStatuses, suggestedWorkspaceName: "javata-dev",
  servicesInventory: { available: true, services: [], detail: "" },
  // 28k Stage 20: two Eclipse workspaces running, one closed, one written by a newer jawata (scenario=eclipse; none otherwise).
  eclipseWorkspaces: scenario === "eclipse"
    ? [
        { id: "/home/u/eclipse-ws/app", name: "app", path: "/home/u/eclipse-ws/app", running: true, newerJawata: false, statusText: "running", projects: [{ name: "app-core", path: "/home/u/eclipse-ws/app-core", open: true }, { name: "app-ui", path: "/home/u/eclipse-ws/app-ui", open: true }] },
        { id: "/home/u/eclipse-ws/plugins", name: "plugins", path: "/home/u/eclipse-ws/plugins", running: true, newerJawata: false, statusText: "running", projects: [{ name: "org.example.plugin", path: "/home/u/eclipse-ws/org.example.plugin", open: true }] },
        { id: "/home/u/eclipse-ws/old", name: "old", path: "/home/u/eclipse-ws/old", running: false, newerJawata: false, statusText: "not running", projects: [{ name: "legacy", path: "/home/u/eclipse-ws/legacy", open: false }] },
        { id: "file:eclipse-5555555555555555.json", name: "next", path: null, running: false, newerJawata: true, statusText: "Eclipse workspace (newer jawata)", projects: [] },
      ]
    : [],
  workspaceRuntimeSettings: ws.map((w) => ({ workspaceName: w, maxHeapMb: null, effectiveMaxHeapMb: 2048, debuggable: false, debugPort: null, plansFolder: w === "javata-dev" ? "/work/plans/javata-dev" : null })),
};
const bundles = ["org.jawata.core", "org.jawata.mcp", "org.jawata.boot", "com.example"];
const areas = Array.from({ length: 54 }, (_, i) => `org.jawata.mcp.area${i}`);
const knowledge = ws.map((w) => ({
  workspace: w, url: "http://x", reachable: true, error: null,
  stats: {
    total: 11622, by_status: { accepted: 342 }, by_language: { java: 11000 }, store: { file: "/home/u/.local/share/jawata/experience.mv.db", bytes: 119738777 },
    by_lane: { code: 11104, domain: 79, experience: 243, patterns: 189, rules: 7 },
    catalogue: { entries: 189, byNamespace: { "java-design-patterns": 187, "jawata-samples": 2 }, cures: { declared: 13, unresolved: 0, clean: true } },
    describing: {
      describedPerBundle: Object.fromEntries(bundles.map((b, i) => [b, 100 + i])), describedAreas: areas, acceptedRows: 400,
      acceptedSample: Array.from({ length: 10 }, (_, i) => ({
        symbol: `org.jawata.mcp.knowledge.StoreCorpus#m${i}`,
        summary: "Builds the next corpus snapshot from the previous one plus only the rows whose change mark moved, and gives up with null on any doubt.",
      })),
    },
  },
}));
const shapes = [
  ["experience/recall/KNOWLEDGE_UNAVAILABLE", 3159, "patterns"], ["experience/recall/KNOWLEDGE_UNAVAILABLE", 1253, "javata-dev"],
  ["inspect/source/PROJECT_LOADING", 1224, "patterns"], ["experience/describe/SYMBOL_NOT_FOUND", 999, "javata-dev"],
  ["experience/recall/KNOWLEDGE_UNAVAILABLE", 994, "orb-strategy"], ["inspect/source/PROJECT_LOADING", 420, "orb-strategy"],
  ["experience/record/INVALID_PARAMETER", 318, "javata-dev"], ["experience/nominate/KNOWLEDGE_UNAVAILABLE", 136, "javata-dev"],
];
const lane = () => ({ seat: "report", nudges: true, silenced: false, reminderReason: "", strikes: 0, remindersShown: 0, lastRemindedAtMillis: 0, nudgedShapes: [], postedShapes: [] });
const bad = scenario === "attention";
const field = {
  utilization: { jawataCalls: 3563259, shellFallbacks: 10060, slips: 3186, ungroundedReads: 6874, percent: 99.7, caveat: "Hook-scoped number: jawata only sees shell fallbacks in clients where its hooks run.", observerPresent: true },
  channels: [["guard", 59, 59], ["observer", 819, 0], ["primer", 47, 46], ["user-prompt", 303, 0]].map(([role, fired, emitted]) => ({
    role, fired, emitted, suppressed: {}, dead: bad && role === "primer", legitimatelyQuiet: false,
  })),
  deadChannels: bad ? ["primer"] : [], legitimatelyQuietChannels: [], silenceLogsRead: ["x"],
  workspaces: ws.map((w, i) => ({
    workspace: w, fieldDir: "x", lane: lane(),
    pile: {
      present: true, contract: 1, totalEvents: 100, failures: 50, successes: 50, badge: i === 0 ? 61 : 0, unreadableLines: 0,
      shapes: shapes.filter((s) => s[2] === w).map(([shape, count]) => ({ shape, count, posted: false, lastSeenMillis: 0 })),
    },
  })),
  badge: bad ? 61 : 0,
  canary: ws.map((w) => ({
    workspace: w, url: "x", recallOk: !(bad && w === "patterns"), recallDetail: bad && w === "patterns" ? "timed out" : "the store answered",
    compilerOk: true, compilerDetail: "the compiler resolved java.lang.String", green: !(bad && w === "patterns"), loading: false,
    loadingSinceMillis: null, checkedAtMillis: 0, recallMillis: 60,
  })),
  canaryHealth: bad ? "degraded" : "green",
  store: { health: "healthy", word: "answering", worstWorkspace: "", slowestMillis: 62, slowAboveMillis: 200, why: "" },
  recall: {
    present: true, applied: 0, rejected: 1, wouldBlock: 2381, blocked: 0, skipped: 4789, unavailable: 3168,
    coverage: "Claude Code on Linux/macOS only. Cursor fires no before-a-tool-call event and no agent-stop event, so a zero here means not observed.",
  },
};
// The roles are read from the shipped role files, so the render never shows descriptions the product no longer has.
const roleFiles = import.meta.glob("../../seats/*.md", { query: "?raw", import: "default", eager: true });
const onCursor = ["chief-engineer", "debugger", "consultant", "btw"];
const seats = Object.values(roleFiles).map((text) => {
  const front = Object.fromEntries(
    text.split("---")[1].split("\n").filter((line) => /^[a-z_]+:/.test(line)).map((line) => [line.slice(0, line.indexOf(":")), line.slice(line.indexOf(":") + 1).trim()]),
  );
  const name = front.name;
  const command = front.command ? `/${front.command}` : null;
  return {
    name, command, pipeline: name.startsWith("spec-"), purpose: front.purpose ?? "", about: front.about ?? "", tools: (front.tools ?? "").replace(/^\[|\]$/g, "").split(",").map((tool) => tool.trim()).filter((tool) => tool !== ""), fires: front.fires ?? "",
    brain: onCursor.includes(name) ? "cursor" : "claude-code", model: onCursor.includes(name) ? "grok-4.7" : "sonnet",
    // 28h-bugfixes D3: main compacts at 256k; btw at 512k on Cursor, which takes no size, so its warning renders
    limit: name === "main" || name === "developer" ? "256k" : "512k",
    runsInAgent: !!command, enabled: name !== "report", deployable: !!command, customised: name === "developer", editsFiles: /[\[,]\s*(Edit|Write|MultiEdit|NotebookEdit|@editors)\s*[,\]]/.test(front.tools ?? ""),
  };
});
const brains = [{ id: "claude-code", label: "Claude Code", installed: true, version: "x", login: "loggedIn", reason: null, loginCommand: "claude", models: ["opus", "sonnet"], hirable: true, takesModel: true, takesCompactionSize: true, writesHeldByInstruction: false }, { id: "cursor", label: "Cursor-Grok", installed: true, version: "x", login: "loggedIn", reason: null, loginCommand: "agent login", models: ["grok-4.7"], hirable: true, takesModel: true, takesCompactionSize: false, writesHeldByInstruction: true }];
const H = {
  get_dashboard: () => dashboard, get_quit_prompt_context: () => ({ workspaces: [] }), field_status: () => field,
  eclipse_workspaces: () => dashboard.eclipseWorkspaces,
  // scenario unreadable: the workspace 'patterns' is reachable but cannot be read; no project rows (every project failed to load)
  resolution_status: () => (scenario === "unreadable"
    ? [{ workspace: "patterns", url: "http://x", reachable: true, projects: [], projectCount: 0, healthy: false,
         warning: "Maven dependency resolution failed for every project of the workspace: could not resolve org.example:missing:1.0", error: null }]
    : []),
  // scenario startall: the start never answers, so Start all stays busy
  start_all_runtimes: () => new Promise(() => {}),
workspace_readability: () => ws.map((w) => ({ workspace: w, readable: !(scenario === "unreadable" && w === "patterns") })),
  knowledge_status: () => (scenario === "slowmemory" ? new Promise(() => {}) : knowledge), experience_verb: () => ({ ok: true }),
  seats_view: () => ({ seats, errors: [], acpBrains: ["claude-code", "cursor"], missingAdapters: [], configurations: ["week", "weekend"], current: "week", changed: true,
    ownTexts: [{ seat: "chief-engineer", date: "2026-11-19", missingTools: ["hire"] }], backups: [{ seat: "pm", file: "pm.md", date: "2026-11-29" }] }),
  // the engine's catalogue (28h D57 (c)): the names only, its default left out
  conversation_models: () => ["Opus 5.5", "Sonnet 5.5", "Haiku 5.5"],
  workflow_view: () => ({ rows: [
    { name: "pm", command: null, parent: "main", role: "lead", escalatesTo: null, signed: { parent: "main", role: "lead", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "architect", command: null, parent: "main", role: "reviewer", escalatesTo: null, signed: { parent: "main", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "consultant", command: null, parent: "main", role: "reviewer", escalatesTo: null, signed: { parent: "main", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "spec-auditor", command: null, parent: "main", role: "reviewer", escalatesTo: null, signed: { parent: "main", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "spec-editor", command: null, parent: "main", role: "reviewer", escalatesTo: null, signed: { parent: "main", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "ux", command: null, parent: "main", role: "reviewer", escalatesTo: null, signed: { parent: "main", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "chief-engineer", command: null, parent: "pm", role: "lead", escalatesTo: null, signed: { parent: "pm", role: "lead", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "test-manager", command: null, parent: "pm", role: "lead", escalatesTo: null, signed: { parent: "pm", role: "lead", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "debugger", command: null, parent: "pm", role: "reviewer", escalatesTo: null, signed: { parent: "pm", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "profiler", command: null, parent: "pm", role: "reviewer", escalatesTo: null, signed: { parent: "pm", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "release-manager", command: null, parent: "main", role: "worker", escalatesTo: null, signed: { parent: "main", role: "worker", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "developer", command: null, parent: "chief-engineer", role: "worker", escalatesTo: null, signed: { parent: "chief-engineer", role: "worker", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "javadoc-writer", command: null, parent: "chief-engineer", role: "worker", escalatesTo: null, signed: { parent: "chief-engineer", role: "worker", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "senior-developer", command: null, parent: "chief-engineer", role: "worker", escalatesTo: null, signed: { parent: "chief-engineer", role: "worker", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "cataloguer", command: null, parent: "chief-engineer", role: "reviewer", escalatesTo: null, signed: { parent: "chief-engineer", role: "reviewer", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "test-writer", command: null, parent: "test-manager", role: "worker", escalatesTo: null, signed: { parent: "test-manager", role: "worker", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false },
    { name: "tester", command: null, parent: "test-manager", role: "worker", escalatesTo: null, signed: { parent: "test-manager", role: "worker", escalatesTo: null }, placed: false, noPlaceReason: null, noFile: false }
  ], places: ["main", "pm", "chief-engineer", "test-manager"], refusals: [], errors: [] }),
  // 28h-bugfixes 1a M1a: the engine's one permission file, as the Settings page reads it
  permissions_view: () => ({ file: "/work/state/access-policy.json", allow: ["/work", "/tmp", "/home/someone/build-cache"],
    deny: ["/home/someone/keys", "/home/someone/build-cache/credentials.xml"], environment: ["GITHUB_TOKEN", "*_API_KEY"] }),
  brains_status: () => brains, get_runtime_status: (a) => runtimeStatuses[a.projectId], get_services_inventory: () => dashboard.servicesInventory,
  probe_services: () => ({ ok: true, durationMs: 840, services: new Array(50).fill({ name: "x" }), detail: "" }),
  deploy_to_agents: () => {
    const row = (client, status, message = "") => ({ client, targetPath: "", status, message, changedSections: [], validationErrors: [] });
    return { mode: "deploy", ok: true, detail: "", durationMs: 1, clients: [
      ...["cursor", "claude", "codex", "copilot_cli", "vscode", "grok", "jawata-chat", "vscode-settings"].map((c) => row(c, "success")),
      row("zed", "skipped"), row("intellij-acp", "skipped"),
      row("vscode-extensions", "success", "Editor extensions, installed through each editor's own command. With `code`: installed jawata chat and jawata Java; removed Language Support for Java(TM) by Red Hat, because jawata Java now brings the Java language support, the Testing view and the debugger, and with it Extension Pack for Java and Test Runner for Java, which need it; the editor removed Debugger for Java, Gradle for Java and Maven for Java with the extension pack they came in. The files came from the release v0.2.3 of haraldwegner/jawata-chat."),
    ] };
  },
};
// Seats scenarios (28h z174 to z187): each clicks through one case and writes what the page then holds into #probe.
if (scenario === "seatfail") {
  brains[1].login = "notLoggedIn";
  H.brain_probe = (a) => ({ brain: a.brain, model: a.model, ok: false, answer: "", error: "usage limit reached", loginCommand: "claude auth login", seconds: 1, modelsUsed: [], costUsd: null });
}
if (scenario === "seatpickfail") H.seat_config_apply = () => Promise.reject("these roles kept their choice: pm: no model called gone");
if (scenario === "seatrowerror") H.seat_change = () => Promise.reject("the engine refused it");
if (scenario === "seatsaid") {
  H.seat_config_apply = () => H.seats_view();
  H.seat_change = () => H.seats_view();
}
const after = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const row = (name) => [...document.querySelectorAll("details.seat-row")].find((d) => d.querySelector(".seat-name")?.textContent === name);
const change = async (select, value) => {
  select.value = value;
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await after(500);
};
const report = (text) => {
  const probe = document.createElement("div");
  probe.id = "probe";
  probe.textContent = text;
  document.body.appendChild(probe);
};
const scenarios = {
  // 28h z74: the red badge 'cannot be read' carries the engine's own reason as its title (mouseover).
  async unreadable() {
    await after(1500);
    const els = [...document.querySelectorAll("span,div,button,td")].filter((e) => e.textContent.trim() === "cannot be read");
    const badge = els.find((e) => e.hasAttribute("title")) ?? els[0];
    report(`badge title=${badge?.getAttribute("title") ?? ""}`);
  },
  // 28h z84: Start all stays disabled after a click, and across a dashboard refresh (settings-changed).
  async startall() {
    const button = () => [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === "Start all");
    button()?.click();
    await after(500);
    const afterClick = button()?.disabled ?? false;
    fire("jawata://settings-changed", null);
    await after(800);
    report(`start all disabled after click=${afterClick} after refresh=${button()?.disabled ?? false}`);
  },
  async seatfail() {
    const lines = [];
    for (const [name, other] of [["chief-engineer", "cursor|"], ["developer", "claude|opus"]]) {
      const d = row(name);
      d.open = true;
      await after(100);
      const select = d.querySelector("select.seat-brain");
      const before = select.value;
      const brain = other.split("|")[0];
      const target = [...select.options].map((o) => o.value).find((v) => v !== before && v.startsWith(`${brain}|`)) ?? other;
      await change(select, target);
      lines.push(`${name}: box kept=${select.value === before && select.value !== ""} connect=${!!d.querySelector(".seat-connect")} loginText=${d.textContent.includes("To log in")}`);
    }
    report(lines.join(" ; "));
  },
  async seatpickfail() {
    const select = document.querySelector(".seat-config select");
    await change(select, "weekend");
    await after(300);
    report(`config box=[${select.value}]`);
  },
  async seatsaveas() {
    [...document.querySelectorAll(".seat-config button")].find((b) => b.textContent.trim() === "Save as…")?.click();
    await after(300);
    const input = document.querySelector(".seat-config input");
    const save = [...document.querySelectorAll(".seat-config button")].find((b) => b.textContent.trim() === "Save");
    report(`name selected=${input.selectionStart === 0 && input.selectionEnd === input.value.length && input.value.length > 0} sameLine=${Math.abs(input.offsetTop - save.offsetTop) < 12}`);
  },
  async seatrowerror() {
    const d = row("developer");
    d.open = true;
    await after(100);
    await change(d.querySelector(".seat-size select"), "768k");
    report(`error in row=${d.textContent.includes("the engine refused it")}`);
  },
  async seatsaid() {
    await change(document.querySelector(".seat-config select"), "weekend");
    const first = document.querySelector(".seat-config").textContent.includes("The next hire uses");
    const d = row("developer");
    d.open = true;
    await after(100);
    await change(d.querySelector(".seat-size select"), "768k");
    report(`said at first=${first} said after an edit=${document.querySelector(".seat-config").textContent.includes("The next hire uses")}`);
  },
};
let cb = 1;
// The listeners the app attached, by event name: the callback id the transformCallback returned for each handler.
const listeners = {};
// Fires an event the way the app receives it: the handler is window["_" + id], called with {event, id, payload}.
const fire = (event, payload) => {
  const id = listeners[event];
  if (id === undefined) throw new Error(`no listener for ${event}`);
  window[`_${id}`]({ event, id, payload });
};
window.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
  transformCallback: (f) => { const id = cb++; window[`_${id}`] = f; return id; },
  unregisterCallback: () => {},
  convertFileSrc: (p) => p,
  invoke: async (cmd, args) => {
    if (cmd.startsWith("plugin:")) {
      if (cmd.includes("listen")) { listeners[args.event] = args.handler; return 1; }
      return cmd.includes("version") ? "4.4.7" : null;
    }
    const h = H[cmd];
    if (!h) { console.warn("mock: no handler for", cmd); return null; }
    return h(args ?? {});
  },
};
window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
window.addEventListener("load", () => {
  const tab = q.get("tab");
  setTimeout(() => {
    if (tab) [...document.querySelectorAll("nav .tab")].find((b) => b.textContent.trim() === tab)?.click();
    setTimeout(() => {
      const click = (label) => [...document.querySelectorAll("button")].find((b) => b.textContent.trim() === label)?.click();
      if (scenario === "deployed" || scenario === "predeploy") click("Deploy to agents");
      if (scenario === "deployed") setTimeout(() => click("Deploy to selected"), 200);
      setTimeout(() => {
        if (q.get("open") === "1") document.querySelectorAll("details").forEach((d) => (d.open = true));
        if (scenarios[scenario]) void scenarios[scenario]().catch((e) => report(`scenario failed: ${e}`));
        document.title = "ready";
      }, scenario === "deployed" || scenario === "predeploy" ? 900 : 0);
    }, 700);
  }, 700);
});
