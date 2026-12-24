import { getVersion } from "@tauri-apps/api/app";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type { Json, ScreensPort } from "@jawata/screens-port";
import * as tauri from "./tauri.ts";

/** The port's calls this host answers with a Tauri command or a plug-in. */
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
    "seatConfigApply", "editorUpdatePrompts", "answerEditorUpdate",
] as const;

/**
 * The port's calls this host declares unsupported: experienceVerb and fieldSetSilence take parameters the Tauri commands do not share
 * one to one, and conversationBrains has no Tauri command.
 */
export const UNSUPPORTED = ["experienceVerb", "fieldSetSilence", "conversationBrains"] as const;

/** Passes a port value to a typed Tauri function; the port carries JSON and the function's type is the one it was built for. */
function from<T>(value: Json): T {
    return value as unknown as T;
}

/** Passes a Tauri answer across the port as JSON. */
function json<T>(answer: Promise<T>): Promise<Json> {
    return answer as unknown as Promise<Json>;
}

function unsupported(name: string): Error {
    return new Error(`${name} is not supported by the Tauri host`);
}

/** The host side of the screens port on Tauri: each call answers through the Tauri command or plug-in of the same meaning. */
export class TauriAdapter implements ScreensPort {
    knowledgeStatus(): Promise<Json> { return json(tauri.knowledgeStatus()); }
    async experienceVerb(): Promise<Json> { throw unsupported("experienceVerb"); }
    updateSettings(settings: Json): Promise<Json> { return json(tauri.updateSettings(from(settings))); }
    resolutionStatus(): Promise<Json> { return json(tauri.resolutionStatus()); }
    fieldStatus(): Promise<Json> { return json(tauri.fieldStatus()); }
    async fieldSetSilence(): Promise<Json> { throw unsupported("fieldSetSilence"); }
    seatsView(): Promise<Json> { return json(tauri.seatsView()); }
    seatChange(seat: string, change: Json): Promise<Json> { return json(tauri.seatChange(seat, from(change))); }
    workflowView(): Promise<Json> { return json(tauri.workflowView()); }
    brainsStatus(ids: string[]): Promise<Json> { return json(tauri.brainsStatus(ids)); }
    brainProbe(brain: string, model: string | null): Promise<Json> { return json(tauri.brainProbe(brain, model)); }
    async conversationBrains(): Promise<Json> { throw unsupported("conversationBrains"); }
    conversationModels(brain: string): Promise<Json> { return json(tauri.conversationModels(brain)); }

    async openDialog(options: Json): Promise<string | null> {
        const picked = await open(from(options));
        return typeof picked === "string" ? picked : null;
    }

    saveDialog(options: Json): Promise<string | null> { return save(from(options)); }

    version(): Promise<string> { return getVersion(); }

    theme(): "light" | "dark" {
        if (typeof window === "undefined") return "light";
        return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
    }

    startupProblem(): Promise<Json> { return json(tauri.startupProblem()); }
    getDashboard(): Promise<Json> { return json(tauri.getDashboard()); }
    addProject(input: Json): Promise<Json> { return json(tauri.addProject(from(input))); }
    setProjectWorkspace(input: Json): Promise<Json> { return json(tauri.setProjectWorkspace(from(input))); }
    renameWorkspace(input: Json): Promise<Json> { return json(tauri.renameWorkspace(from(input))); }
    setWorkspaceMaxHeap(workspaceName: string, maxHeapMb: number | null): Promise<Json> {
        return json(tauri.setWorkspaceMaxHeap(workspaceName, maxHeapMb));
    }
    setWorkspacePlansFolder(workspaceName: string, folder: string | null): Promise<Json> {
        return json(tauri.setWorkspacePlansFolder(workspaceName, folder));
    }
    setWorkspaceDebuggable(workspaceName: string, debuggable: boolean): Promise<Json> {
        return json(tauri.setWorkspaceDebuggable(workspaceName, debuggable));
    }
    deleteWorkspace(workspaceName: string): Promise<Json> { return json(tauri.deleteWorkspace(workspaceName)); }
    renameProject(input: Json): Promise<Json> { return json(tauri.renameProject(from(input))); }
    deleteProject(projectId: string): Promise<Json> { return json(tauri.deleteProject(projectId)); }
    startAllRuntimes(): Promise<Json> { return json(tauri.startAllRuntimes()); }
    stopAllRuntimes(): Promise<Json> { return json(tauri.stopAllRuntimes()); }
    reloadAllRuntimes(): Promise<Json> { return json(tauri.reloadAllRuntimes()); }
    deleteAllProjects(): Promise<Json> { return json(tauri.deleteAllProjects()); }
    discoverWorkspaceProjects(workspaceFile: string): Promise<Json> {
        return json(tauri.discoverWorkspaceProjects(workspaceFile));
    }
    scanFolderForProjects(folder: string): Promise<Json> { return json(tauri.scanFolderForProjects(folder)); }
    importWorkspaceProjects(input: Json): Promise<Json> { return json(tauri.importWorkspaceProjects(from(input))); }
    permissionsView(): Promise<Json> { return json(tauri.permissionsView()); }
    savePermissions(allow: string[], deny: string[], environment: string[], shellWithoutHooks: string): Promise<Json> {
        return json(tauri.savePermissions(allow, deny, environment, shellWithoutHooks));
    }
    setAutostartOnBoot(enabled: boolean): Promise<Json> { return json(tauri.setAutostartOnBoot(enabled)); }
    redetectMcpClientPaths(): Promise<Json> { return json(tauri.redetectMcpClientPaths()); }
    downloadOrUpdateJawata(): Promise<Json> { return json(tauri.downloadOrUpdateJawata()); }
    startRuntime(projectId: string): Promise<Json> { return json(tauri.startRuntime(projectId)); }
    stopRuntime(projectId: string): Promise<Json> { return json(tauri.stopRuntime(projectId)); }
    getRuntimeStatus(projectId: string): Promise<Json> { return json(tauri.getRuntimeStatus(projectId)); }
    getServicesInventory(): Promise<Json> { return json(tauri.getServicesInventory()); }
    cleanLogs(): Promise<Json> { return json(tauri.cleanLogs()); }
    cleanWorkspaces(): Promise<Json> { return json(tauri.cleanWorkspaces()); }
    cleanGeneratedData(): Promise<Json> { return json(tauri.cleanGeneratedData()); }
    probeServices(): Promise<Json> { return json(tauri.probeServices()); }
    deployToAgents(input: Json): Promise<Json> { return json(tauri.deployToAgents(from(input))); }
    deploySeats(): Promise<Json> { return json(tauri.deploySeats()); }
    getQuitPromptContext(): Promise<Json> { return json(tauri.getQuitPromptContext()); }
    performQuitAction(action: "cancel" | "hideToTray" | "stopAndQuit" | "quit"): Promise<Json> {
        return json(tauri.performQuitAction(action));
    }
    workspaceReadability(): Promise<Json> { return json(tauri.workspaceReadability()); }
    eclipseWorkspaces(): Promise<Json> { return json(tauri.eclipseWorkspaces()); }
    forgetEclipseWorkspace(path: string): Promise<Json> { return json(tauri.forgetEclipseWorkspace(path)); }
    editorTheme(): Promise<Json> { return json(tauri.editorTheme()); }
    engineVersions(): Promise<Json> { return json(tauri.engineVersions()); }
    brainConnect(brain: string): Promise<Json> { return json(tauri.brainConnect(brain)); }
    seatConfigSave(name: string): Promise<Json> { return json(tauri.seatConfigSave(name)); }
    seatConfigApply(name: string): Promise<Json> { return json(tauri.seatConfigApply(name)); }
    editorUpdatePrompts(): Promise<Json> { return json(tauri.editorUpdatePrompts()); }
    answerEditorUpdate(id: string, update: boolean): Promise<Json> {
        return json(tauri.answerEditorUpdate(id, update));
    }
}

/** Subscribes to a Tauri event; the handler gets its payload. Answers the unlisten function, as Tauri's listen does. */
export function onEvent<T = Json>(name: string, handler: (payload: T) => void): Promise<UnlistenFn> {
    return listen<T>(name, (event) => handler(event.payload));
}

/** Asks the person for several folders; null when they cancelled. */
export async function openFolders(options: Json): Promise<string[] | null> {
    const picked = await open(from({ ...(options as object), multiple: true }));
    if (picked === null) return null;
    return Array.isArray(picked) ? picked : [picked];
}

const adapter = new TauriAdapter();

export const openDialog = (options: Json): Promise<string | null> => adapter.openDialog(options);
export const saveDialog = (options: Json): Promise<string | null> => adapter.saveDialog(options);
export const version = (): Promise<string> => adapter.version();
