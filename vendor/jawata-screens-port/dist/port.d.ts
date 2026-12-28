/**
 * The one port between jawata's screens and the host they run in. Every host (Eclipse's browser widget now, Theia later) answers it with
 * one small adapter, and the screens never know which host they are in.
 */
/** Any value that crosses the port: JSON, the only thing both sides can read. */
export type Json = null | boolean | number | string | Json[] | {
    [key: string]: Json;
};
/** How a call crosses the line: answered at once, or a promise answered later and never on the interface thread. */
export type CallKind = 'at-once' | 'promise';
/** Who answers a call: the resident engine, the studio's own backend, or the host window and machine. */
export type Owner = 'engine' | 'manager' | 'host';
/** What the host can do for a screen. */
export interface ScreensPort {
    /** What the knowledge store holds. */
    knowledgeStatus(): Promise<Json>;
    /** One action on the knowledge store, from the host's allowed list. */
    experienceVerb(verb: string, args: Json): Promise<Json>;
    /** Changes the memory settings; the two kept on the page of Preferences are not sent here. */
    updateSettings(input: Json): Promise<Json>;
    /** Whether each running engine answers and which projects it cannot read: a list, one row per workspace, from the manager. */
    resolutionStatus(): Promise<Json>;
    /** The failures the engine recorded on this machine. */
    fieldStatus(): Promise<Json>;
    /** Switches the failure reminders on or off, on the engine the host reaches; a host with several engines sets it on each, inside its own answer. */
    fieldSetSilence(silenced: boolean): Promise<Json>;
    /** The seats with their settings. */
    seatsView(): Promise<Json>;
    /** Proposes a change to one seat; held until the page's Apply. */
    seatChange(seat: string, change: Json): Promise<Json>;
    /** Who hires whom. */
    workflowView(): Promise<Json>;
    /** Which brains this machine has. */
    brainsStatus(ids: string[]): Promise<Json>;
    /** A one-word test run through a brain. */
    brainProbe(brain: string, model: string | null): Promise<Json>;
    /** The brains the chat can run on, ready or with the command that installs the adapter; starts no program. */
    conversationBrains(): Promise<Json>;
    /** The models a conversation brain's own session offers; the first ask opens one session of it, so it is asked only when the person opens the choice. */
    conversationModels(brain: string): Promise<Json>;
    /** Asks the person for a file or folder to read; null when they cancelled. */
    openDialog(options: Json): Promise<string | null>;
    /** Asks the person where to write a file; null when they cancelled. */
    saveDialog(options: Json): Promise<string | null>;
    /** Reads a text file the person named; answers its whole text, and rejects, naming the path, when it cannot be read. */
    readDocument(path: string): Promise<string>;
    /** Writes a text file only when it still holds `expected`, so a change made meanwhile is never overwritten; rejects, naming the path, when it holds something else or cannot be written. */
    writeDocument(path: string, text: string, expected: string): Promise<Json>;
    /** The product's version. */
    version(): Promise<string>;
    /** Whether the host is light or dark now; the one call answered at once, so a screen draws the right colours first time. */
    theme(): 'light' | 'dark';
    /** Whether the host has a startup problem to show before the page draws. */
    startupProblem(): Promise<Json>;
    /** The dashboard: the settings, the projects and the status of every service. */
    getDashboard(): Promise<Json>;
    /** Adds a project to a workspace. */
    addProject(input: Json): Promise<Json>;
    /** Moves a project to another workspace. */
    setProjectWorkspace(input: Json): Promise<Json>;
    /** Renames a workspace. */
    renameWorkspace(input: Json): Promise<Json>;
    /** Sets a workspace's heap ceiling, or clears it with null. */
    setWorkspaceMaxHeap(workspaceName: string, maxHeapMb: number | null): Promise<Json>;
    /** Names the folder a workspace keeps its plans in, or clears it with null. */
    setWorkspacePlansFolder(workspaceName: string, folder: string | null): Promise<Json>;
    /** Turns the debug agent on or off for a workspace. */
    setWorkspaceDebuggable(workspaceName: string, debuggable: boolean): Promise<Json>;
    /** Deletes a workspace and its projects. */
    deleteWorkspace(workspaceName: string): Promise<Json>;
    /** Renames a project. */
    renameProject(input: Json): Promise<Json>;
    /** Deletes one project. */
    deleteProject(projectId: string): Promise<Json>;
    /** Starts every project's service. */
    startAllRuntimes(): Promise<Json>;
    /** Stops every project's service. */
    stopAllRuntimes(): Promise<Json>;
    /** Stops and starts again every service. */
    reloadAllRuntimes(): Promise<Json>;
    /** Starts the named workspaces, or joins the one start already running for them. */
    startWorkspaces(workspaceNames: string[]): Promise<Json>;
    /** Whether a fleet start runs now, for the page's busy state and its Start buttons. */
    fleetStartRunning(): Promise<Json>;
    /** Deletes every project. */
    deleteAllProjects(): Promise<Json>;
    /** Lists the projects a workspace file names. */
    discoverWorkspaceProjects(workspaceFile: string): Promise<Json>;
    /** Lists the Java projects found in a folder. */
    scanFolderForProjects(folder: string): Promise<Json>;
    /** Imports the selected projects into a workspace. */
    importWorkspaceProjects(input: Json): Promise<Json>;
    /** The engine's permission file: the allow, deny and environment lists. */
    permissionsView(): Promise<Json>;
    /** Writes the engine's permission lists. */
    savePermissions(allow: string[], deny: string[], environment: string[], shellWithoutHooks: string): Promise<Json>;
    /** Turns the start at login on or off. */
    setAutostartOnBoot(enabled: boolean): Promise<Json>;
    /** Looks again for the agents' configuration paths. */
    redetectMcpClientPaths(): Promise<Json>;
    /** Downloads the engine, or updates it to the newest release. */
    downloadOrUpdateJawata(): Promise<Json>;
    /** Starts one project's service. */
    startRuntime(projectId: string): Promise<Json>;
    /** Stops one project's service. */
    stopRuntime(projectId: string): Promise<Json>;
    /** The status of one project's service. */
    getRuntimeStatus(projectId: string): Promise<Json>;
    /** What services the installed engine offers. */
    getServicesInventory(): Promise<Json>;
    /** Deletes the log files. */
    cleanLogs(): Promise<Json>;
    /** Deletes the workspace data. */
    cleanWorkspaces(): Promise<Json>;
    /** Deletes the generated data. */
    cleanGeneratedData(): Promise<Json>;
    /** Runs the installed engine's service probe. */
    probeServices(): Promise<Json>;
    /** Writes the engine's configuration into the agents' files. */
    deployToAgents(input: Json): Promise<Json>;
    /** Writes the seat commands into the agents' files. */
    deploySeats(): Promise<Json>;
    /** What the quit prompt needs: the running services and whether the tray is on. */
    getQuitPromptContext(): Promise<Json>;
    /** Quits, hides to the tray, or stops the services and quits, as the person chose. */
    performQuitAction(action: 'cancel' | 'hideToTray' | 'stopAndQuit' | 'quit' | 'compactAndQuit' | 'cancelCompaction'): Promise<Json>;
    /** Whether each workspace can be read, as its last canary said. */
    workspaceReadability(): Promise<Json>;
    /** The Eclipse workspaces, running or not. */
    eclipseWorkspaces(): Promise<Json>;
    /** Stops listing one Eclipse workspace that is not running. */
    forgetEclipseWorkspace(path: string): Promise<Json>;
    /** The editor's colour theme as the editor left it, or null. */
    editorTheme(): Promise<Json>;
    /** The version each workspace's engine reports about itself. */
    engineVersions(): Promise<Json>;
    /** Starts a brain's own login; the browser opens and the person signs in. */
    brainConnect(brain: string): Promise<Json>;
    /** Stores every seat's shown choice under a name. */
    seatConfigSave(name: string): Promise<Json>;
    /** Stores a saved configuration's choices for the seats. */
    seatConfigApply(name: string): Promise<Json>;
    /** The editor workspaces that need updating, each with its projects. */
    editorUpdatePrompts(): Promise<Json>;
    /** Answers one editor workspace's question: update it, or not now. */
    answerEditorUpdate(id: string, update: boolean): Promise<Json>;
    /** The Java found on this machine against the minimum version the engine's published version file names. Answers { found, version, folder, minimum, met }: found and met are booleans, version and folder are null when none is found, minimum is a number or null. */
    javaStatus(): Promise<Json>;
    /** The licensing state: what the licence covers. */
    licenseStatus(): Promise<Json>;
    /** The language verticals with the prerequisite each needs, { id, label, met, version, folder, missing }, and the other languages that have only the horizontal part. */
    languageVerticals(): Promise<Json>;
    /** Checks for a clangd of version 20 or newer, the prerequisite of the C++ vertical; downloads nothing. Answers { found, version, folder, minimum, met, missing }. */
    clangdCheck(): Promise<Json>;
    /** Installs or updates the adapter of one agent program, with the install command the conversation brains name for it. */
    adapterInstall(brain: string): Promise<Json>;
    /** Installs or updates the IDE. */
    ideUpdate(): Promise<Json>;
    studioInstall(): Promise<Json>;
}
/**
 * How each call of the port crosses the line. The type requires every member, so a call added to the port and left out here, or named
 * here and not on the port, fails to compile.
 * @public a host outside this repository (Eclipse's Java side) reads it to know what it must answer at once
 */
export declare const PORT_CALLS: {
    readonly [K in keyof Required<ScreensPort>]: {
        readonly kind: CallKind;
        readonly owner: Owner;
    };
};
/**
 * The events a host sends the screens, each with the owner that fires it. The type requires every name listed, so an event added here
 * without its owner, or an owner outside the three, fails to compile.
 * @public a host outside this repository (Eclipse's Java side) reads it to know which events it must send, and from whom
 */
export declare const PORT_EVENTS: {
    readonly 'jawata://settings-changed': {
        readonly owner: 'manager';
    };
    readonly 'jawata://editor-prompts-changed': {
        readonly owner: 'manager';
    };
    readonly 'jawata://quit-requested': {
        readonly owner: 'host';
    };
    readonly 'jawata://brain-login-failed': {
        readonly owner: 'manager';
    };
};
/** The full name of an event the port sends. */
export type PortEventName = keyof typeof PORT_EVENTS;
/**
 * The style names a host sets on the page's root element to give the screens its theme: colours, accent, font and its size. The stylesheet
 * gives each a value of its own for a host that sets none; the warning and danger colours are the screens' own and no host sets them.
 * @public a host outside this repository (Eclipse's adapter) sets exactly these, and its test holds it to this list
 */
export declare const HOST_VARIABLES: readonly ['--screen-background', '--screen-foreground', '--screen-accent', '--screen-font', '--screen-font-size'];
