import type { DeployMode } from "./api/tauri";

/**
 * The labels of the Agent deploy panel. `busy` is the shared flag that a deploy or a remove
 * holds; `running` is the mode of the run this panel started, or null when none (a seat deploy
 * started elsewhere holds the flag too, and then the Deploy button still says Deploying...).
 */
export function deployLabels(
  busy: boolean,
  running: DeployMode | null,
): { deployButton: string; removeButton: string; status: string } {
  if (!busy) {
    return { deployButton: "Deploy to agents", removeButton: "Remove from agents", status: "" };
  }
  if (running === "delete") {
    return {
      deployButton: "Deploy to agents",
      removeButton: "Removing...",
      status: "Removing jawata's entries from the agents...",
    };
  }
  return { deployButton: "Deploying...", removeButton: "Remove from agents", status: "" };
}
