import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { Json, ScreensPort } from "@jawata/screens-port";

/** Sends a Tauri command with its arguments; the adapter's one way to the Tauri side. */
export type Invoker = (command: string, args?: Record<string, unknown>) => Promise<unknown>;

const defaultInvoker: Invoker = (command, args) => invoke(command, args);

/** The manager-owned calls, served by the one `port_call` command under their port name (the door table in call_table.rs). */
export const PORT_CALL_NAMES = [
    "updateSettings", "workflowView", "getDashboard", "addProject", "setProjectWorkspace", "renameWorkspace",
    "setWorkspaceMaxHeap", "setWorkspacePlansFolder", "setWorkspaceDebuggable", "deleteWorkspace",
    "renameProject", "deleteProject", "startAllRuntimes", "stopAllRuntimes", "reloadAllRuntimes",
    "deleteAllProjects", "discoverWorkspaceProjects", "scanFolderForProjects", "importWorkspaceProjects",
    "permissionsView", "savePermissions", "redetectMcpClientPaths", "downloadOrUpdateJawata", "startRuntime",
    "stopRuntime", "getRuntimeStatus", "getServicesInventory", "cleanLogs", "cleanWorkspaces",
    "cleanGeneratedData", "probeServices", "deployToAgents", "deploySeats", "workspaceReadability",
    "eclipseWorkspaces", "forgetEclipseWorkspace", "editorUpdatePrompts", "answerEditorUpdate",
    "resolutionStatus", "engineVersions",
    "javaStatus", "languageVerticals", "clangdCheck", "licenseStatus",
    "startWorkspaces", "fleetStartRunning",
] as const;

/** The port's calls this host answers with a Tauri command, a plug-in, or the one port_call command. */
export const ANSWERED = [
    "knowledgeStatus", "resolutionStatus", "fieldStatus", "seatsView", "seatChange", "workflowView",
    "brainsStatus", "brainProbe", "conversationModels", "openDialog", "saveDialog", "version", "theme",
    "startupProblem", "getDashboard", "addProject", "setProjectWorkspace", "renameWorkspace",
    "setWorkspaceMaxHeap", "setWorkspacePlansFolder", "setWorkspaceDebuggable", "deleteWorkspace",
    "renameProject", "deleteProject", "startAllRuntimes", "stopAllRuntimes", "reloadAllRuntimes",
    "deleteAllProjects", "discoverWorkspaceProjects", "scanFolderForProjects", "importWorkspaceProjects",
    "updateSettings", "permissionsView", "savePermissions", "setAutostartOnBoot", "redetectMcpClientPaths",
    "downloadOrUpdateJawata", "startRuntime", "stopRuntime", "getRuntimeStatus", "getServicesInventory",
    "cleanLogs", "cleanWorkspaces", "cleanGeneratedData", "probeServices", "deployToAgents", "deploySeats",
    "getQuitPromptContext", "performQuitAction", "workspaceReadability", "eclipseWorkspaces",
    "forgetEclipseWorkspace", "editorTheme", "engineVersions", "brainConnect", "seatConfigSave",
    "seatConfigApply", "editorUpdatePrompts", "answerEditorUpdate", "experienceVerb", "fieldSetSilence",
    "javaStatus", "languageVerticals", "clangdCheck", "licenseStatus", "startWorkspaces", "fleetStartRunning",
] as const;

/**
 * The port's calls this host declares unsupported: conversationBrains has no Tauri command; studioInstall is the
 * jawata-ide host's offer to install the studio, which the studio itself has no use for.
 */
export const UNSUPPORTED = ["conversationBrains", "adapterInstall", "ideUpdate", "readDocument", "writeDocument", "studioInstall"] as const;

function unsupported(name: string): Error {
    return new Error(`${name} is not supported by the Tauri host`);
}

/** The host side of the screens port on Tauri: each call answers through the Tauri command or plug-in of the same meaning. */
export class TauriAdapter implements ScreensPort {
    private readonly invoker: Invoker;

    constructor(invoker: Invoker = defaultInvoker) {
        this.invoker = invoker;
    }

    private managed(name: string, args: Record<string, unknown>): Promise<Json> { return this.invoker("port_call", { name, args }) as Promise<Json>; }
    private typed(command: string, args?: Record<string, unknown>): Promise<Json> { return this.invoker(command, args) as Promise<Json>; }

    knowledgeStatus(): Promise<Json> { return this.typed("knowledge_status"); }
    async experienceVerb(verb: string, args: Json): Promise<Json> {
        const { workspace, ...rest } = args as Record<string, unknown>;
        return this.typed("experience_verb", { workspace, kind: verb, args: rest });
    }
    updateSettings(settings: Json): Promise<Json> { return this.managed("updateSettings", { input: settings }); }
    resolutionStatus(): Promise<Json> { return this.managed("resolutionStatus", {}); }
    fieldStatus(): Promise<Json> { return this.typed("field_status"); }
    fieldSetSilence(silenced: boolean): Promise<Json> {
        return this.typed("field_set_silence", { workspace: null, nudges: null, silenced });
    }
    seatsView(): Promise<Json> { return this.typed("seats_view"); }
    seatChange(seat: string, change: Json): Promise<Json> { return this.typed("seat_change", { seat, change }); }
    workflowView(): Promise<Json> { return this.managed("workflowView", {}); }
    brainsStatus(ids: string[]): Promise<Json> { return this.typed("brains_status", { ids }); }
    brainProbe(brain: string, model: string | null): Promise<Json> { return this.typed("brain_probe", { brain, model }); }
    async conversationBrains(): Promise<Json> { throw unsupported("conversationBrains"); }
    javaStatus(): Promise<Json> { return this.managed("javaStatus", {}); }
    languageVerticals(): Promise<Json> { return this.managed("languageVerticals", {}); }
    clangdCheck(): Promise<Json> { return this.managed("clangdCheck", {}); }
    licenseStatus(): Promise<Json> { return this.managed("licenseStatus", {}); }
    async adapterInstall(brain: string): Promise<Json> { throw unsupported("adapterInstall"); }
    async ideUpdate(): Promise<Json> { throw unsupported("ideUpdate"); }
    async studioInstall(): Promise<Json> { throw unsupported("studioInstall"); }
    async readDocument(path: string): Promise<string> { throw unsupported("readDocument"); }
    async writeDocument(path: string, text: string, expected: string): Promise<Json> { throw unsupported("writeDocument"); }
    conversationModels(brain: string): Promise<Json> { return this.typed("conversation_models", { brain }); }

    async openDialog(options: Json): Promise<string | null> {
        const picked = await open(options as never);
        return typeof picked === "string" ? picked : null;
    }

    saveDialog(options: Json): Promise<string | null> { return save(options as never); }

    version(): Promise<string> { return getVersion(); }

    theme(): "light" | "dark" {
        if (typeof window === "undefined") return "light";
        return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
    }

    startupProblem(): Promise<Json> { return this.typed("startup_problem"); }
    getDashboard(): Promise<Json> { return this.managed("getDashboard", {}); }
    addProject(input: Json): Promise<Json> { return this.managed("addProject", { input }); }
    setProjectWorkspace(input: Json): Promise<Json> { return this.managed("setProjectWorkspace", { input }); }
    renameWorkspace(input: Json): Promise<Json> { return this.managed("renameWorkspace", { input }); }
    setWorkspaceMaxHeap(workspaceName: string, maxHeapMb: number | null): Promise<Json> {
        return this.managed("setWorkspaceMaxHeap", { workspaceName, maxHeapMb });
    }
    setWorkspacePlansFolder(workspaceName: string, folder: string | null): Promise<Json> {
        return this.managed("setWorkspacePlansFolder", { workspaceName, folder });
    }
    setWorkspaceDebuggable(workspaceName: string, debuggable: boolean): Promise<Json> {
        return this.managed("setWorkspaceDebuggable", { workspaceName, debuggable });
    }
    deleteWorkspace(workspaceName: string): Promise<Json> { return this.managed("deleteWorkspace", { workspaceName }); }
    renameProject(input: Json): Promise<Json> { return this.managed("renameProject", { input }); }
    deleteProject(projectId: string): Promise<Json> { return this.managed("deleteProject", { projectId }); }
    startAllRuntimes(): Promise<Json> { return this.managed("startAllRuntimes", {}); }
    stopAllRuntimes(): Promise<Json> { return this.managed("stopAllRuntimes", {}); }
    reloadAllRuntimes(): Promise<Json> { return this.managed("reloadAllRuntimes", {}); }
    startWorkspaces(workspaceNames: string[]): Promise<Json> { return this.managed("startWorkspaces", { workspaceNames }); }
    fleetStartRunning(): Promise<Json> { return this.managed("fleetStartRunning", {}); }
    deleteAllProjects(): Promise<Json> { return this.managed("deleteAllProjects", {}); }
    discoverWorkspaceProjects(workspaceFile: string): Promise<Json> { return this.managed("discoverWorkspaceProjects", { workspaceFile }); }
    scanFolderForProjects(folder: string): Promise<Json> { return this.managed("scanFolderForProjects", { folder }); }
    importWorkspaceProjects(input: Json): Promise<Json> { return this.managed("importWorkspaceProjects", { input }); }
    permissionsView(): Promise<Json> { return this.managed("permissionsView", {}); }
    savePermissions(allow: string[], deny: string[], environment: string[], shellWithoutHooks: string): Promise<Json> {
        return this.managed("savePermissions", { allow, deny, environment, shellWithoutHooks });
    }
    setAutostartOnBoot(enabled: boolean): Promise<Json> { return this.typed("set_autostart_on_boot", { enabled }); }
    redetectMcpClientPaths(): Promise<Json> { return this.managed("redetectMcpClientPaths", {}); }
    downloadOrUpdateJawata(): Promise<Json> { return this.managed("downloadOrUpdateJawata", {}); }
    startRuntime(projectId: string): Promise<Json> { return this.managed("startRuntime", { projectId }); }
    stopRuntime(projectId: string): Promise<Json> { return this.managed("stopRuntime", { projectId }); }
    getRuntimeStatus(projectId: string): Promise<Json> { return this.managed("getRuntimeStatus", { projectId }); }
    getServicesInventory(): Promise<Json> { return this.managed("getServicesInventory", {}); }
    cleanLogs(): Promise<Json> { return this.managed("cleanLogs", {}); }
    cleanWorkspaces(): Promise<Json> { return this.managed("cleanWorkspaces", {}); }
    cleanGeneratedData(): Promise<Json> { return this.managed("cleanGeneratedData", {}); }
    probeServices(): Promise<Json> { return this.managed("probeServices", {}); }
    deployToAgents(input: Json): Promise<Json> { return this.managed("deployToAgents", { input }); }
    deploySeats(): Promise<Json> { return this.managed("deploySeats", {}); }
    getQuitPromptContext(): Promise<Json> { return this.typed("get_quit_prompt_context"); }
    performQuitAction(action: "cancel" | "hideToTray" | "stopAndQuit" | "quit" | "compactAndQuit" | "cancelCompaction"): Promise<Json> { return this.typed("perform_quit_action", { action }); }
    workspaceReadability(): Promise<Json> { return this.managed("workspaceReadability", {}); }
    eclipseWorkspaces(): Promise<Json> { return this.managed("eclipseWorkspaces", {}); }
    forgetEclipseWorkspace(path: string): Promise<Json> { return this.managed("forgetEclipseWorkspace", { path }); }
    editorTheme(): Promise<Json> { return this.typed("editor_theme"); }
    engineVersions(): Promise<Json> { return this.managed("engineVersions", {}); }
    brainConnect(brain: string): Promise<Json> { return this.typed("brain_connect", { brain }); }
    seatConfigSave(name: string): Promise<Json> { return this.typed("seat_config_save", { name }); }
    seatConfigApply(name: string): Promise<Json> { return this.typed("seat_config_apply", { name }); }
    editorUpdatePrompts(): Promise<Json> { return this.managed("editorUpdatePrompts", {}); }
    answerEditorUpdate(id: string, update: boolean): Promise<Json> { return this.managed("answerEditorUpdate", { id, update }); }
}

/** Subscribes to a Tauri event; the handler gets its payload. Answers the unlisten function, as Tauri's listen does. */
export function onEvent<T = Json>(name: string, handler: (payload: T) => void): Promise<UnlistenFn> {
    return listen<T>(name, (event) => handler(event.payload));
}

/** Asks the person for several folders; null when they cancelled. */
export async function openFolders(options: Json): Promise<string[] | null> {
    const picked = await open({ ...(options as object), multiple: true } as never);
    if (picked === null) return null;
    return Array.isArray(picked) ? picked : [picked];
}
