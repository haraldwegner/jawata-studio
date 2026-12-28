/**
 * The one port between jawata's screens and the host they run in. Every host (Eclipse's browser widget now, Theia later) answers it with
 * one small adapter, and the screens never know which host they are in.
 */
/**
 * How each call of the port crosses the line. The type requires every member, so a call added to the port and left out here, or named
 * here and not on the port, fails to compile.
 * @public a host outside this repository (Eclipse's Java side) reads it to know what it must answer at once
 */
export const PORT_CALLS = {
    knowledgeStatus: { kind: 'promise', owner: 'engine' },
    experienceVerb: { kind: 'promise', owner: 'engine' },
    updateSettings: { kind: 'promise', owner: 'manager' },
    resolutionStatus: { kind: 'promise', owner: 'manager' },
    fieldStatus: { kind: 'promise', owner: 'engine' },
    fieldSetSilence: { kind: 'promise', owner: 'engine' },
    seatsView: { kind: 'promise', owner: 'engine' },
    seatChange: { kind: 'promise', owner: 'engine' },
    workflowView: { kind: 'promise', owner: 'manager' },
    brainsStatus: { kind: 'promise', owner: 'engine' },
    brainProbe: { kind: 'promise', owner: 'engine' },
    conversationBrains: { kind: 'promise', owner: 'engine' },
    conversationModels: { kind: 'promise', owner: 'engine' },
    openDialog: { kind: 'promise', owner: 'host' },
    saveDialog: { kind: 'promise', owner: 'host' },
    readDocument: { kind: 'promise', owner: 'host' },
    writeDocument: { kind: 'promise', owner: 'host' },
    version: { kind: 'promise', owner: 'host' },
    theme: { kind: 'at-once', owner: 'host' },
    startupProblem: { kind: 'promise', owner: 'host' },
    getDashboard: { kind: 'promise', owner: 'manager' },
    addProject: { kind: 'promise', owner: 'manager' },
    setProjectWorkspace: { kind: 'promise', owner: 'manager' },
    renameWorkspace: { kind: 'promise', owner: 'manager' },
    setWorkspaceMaxHeap: { kind: 'promise', owner: 'manager' },
    setWorkspacePlansFolder: { kind: 'promise', owner: 'manager' },
    setWorkspaceDebuggable: { kind: 'promise', owner: 'manager' },
    deleteWorkspace: { kind: 'promise', owner: 'manager' },
    renameProject: { kind: 'promise', owner: 'manager' },
    deleteProject: { kind: 'promise', owner: 'manager' },
    startAllRuntimes: { kind: 'promise', owner: 'manager' },
    stopAllRuntimes: { kind: 'promise', owner: 'manager' },
    reloadAllRuntimes: { kind: 'promise', owner: 'manager' },
    startWorkspaces: { kind: 'promise', owner: 'manager' },
    fleetStartRunning: { kind: 'promise', owner: 'manager' },
    deleteAllProjects: { kind: 'promise', owner: 'manager' },
    discoverWorkspaceProjects: { kind: 'promise', owner: 'manager' },
    scanFolderForProjects: { kind: 'promise', owner: 'manager' },
    importWorkspaceProjects: { kind: 'promise', owner: 'manager' },
    permissionsView: { kind: 'promise', owner: 'manager' },
    savePermissions: { kind: 'promise', owner: 'manager' },
    setAutostartOnBoot: { kind: 'promise', owner: 'host' },
    redetectMcpClientPaths: { kind: 'promise', owner: 'manager' },
    downloadOrUpdateJawata: { kind: 'promise', owner: 'manager' },
    startRuntime: { kind: 'promise', owner: 'manager' },
    stopRuntime: { kind: 'promise', owner: 'manager' },
    getRuntimeStatus: { kind: 'promise', owner: 'manager' },
    getServicesInventory: { kind: 'promise', owner: 'manager' },
    cleanLogs: { kind: 'promise', owner: 'manager' },
    cleanWorkspaces: { kind: 'promise', owner: 'manager' },
    cleanGeneratedData: { kind: 'promise', owner: 'manager' },
    probeServices: { kind: 'promise', owner: 'manager' },
    deployToAgents: { kind: 'promise', owner: 'manager' },
    deploySeats: { kind: 'promise', owner: 'manager' },
    getQuitPromptContext: { kind: 'promise', owner: 'host' },
    performQuitAction: { kind: 'promise', owner: 'host' },
    workspaceReadability: { kind: 'promise', owner: 'manager' },
    eclipseWorkspaces: { kind: 'promise', owner: 'manager' },
    forgetEclipseWorkspace: { kind: 'promise', owner: 'manager' },
    editorTheme: { kind: 'promise', owner: 'host' },
    engineVersions: { kind: 'promise', owner: 'manager' },
    brainConnect: { kind: 'promise', owner: 'engine' },
    seatConfigSave: { kind: 'promise', owner: 'engine' },
    seatConfigApply: { kind: 'promise', owner: 'engine' },
    editorUpdatePrompts: { kind: 'promise', owner: 'manager' },
    answerEditorUpdate: { kind: 'promise', owner: 'manager' },
    javaStatus: { kind: 'promise', owner: 'manager' },
    licenseStatus: { kind: 'promise', owner: 'manager' },
    languageVerticals: { kind: 'promise', owner: 'manager' },
    clangdCheck: { kind: 'promise', owner: 'manager' },
    adapterInstall: { kind: 'promise', owner: 'host' },
    ideUpdate: { kind: 'promise', owner: 'host' },
    studioInstall: { kind: 'promise', owner: 'host' },
};
/**
 * The events a host sends the screens, each with the owner that fires it. The type requires every name listed, so an event added here
 * without its owner, or an owner outside the three, fails to compile.
 * @public a host outside this repository (Eclipse's Java side) reads it to know which events it must send, and from whom
 */
export const PORT_EVENTS = {
    'jawata://settings-changed': { owner: 'manager' },
    'jawata://editor-prompts-changed': { owner: 'manager' },
    'jawata://quit-requested': { owner: 'host' },
    'jawata://brain-login-failed': { owner: 'manager' },
};
/**
 * The style names a host sets on the page's root element to give the screens its theme: colours, accent, font and its size. The stylesheet
 * gives each a value of its own for a host that sets none; the warning and danger colours are the screens' own and no host sets them.
 * @public a host outside this repository (Eclipse's adapter) sets exactly these, and its test holds it to this list
 */
export const HOST_VARIABLES = ['--screen-background', '--screen-foreground', '--screen-accent', '--screen-font', '--screen-font-size'];
