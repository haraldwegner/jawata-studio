/** The failure text of a port call when no engine door is found. With no engine running, that is the no-engine fact, and the Screens view does not show it as an error banner. */
export const NO_ENGINE_MARK = "the studio door was not found";

/** True when the failure message names the no-engine fact. An empty or missing message is not one. */
export function isNoEngineError(message: string | undefined): boolean {
  if (!message) return false;
  return message.includes(NO_ENGINE_MARK);
}

/** The text the error banner shows: undefined when there is nothing to show or the failure is the no-engine fact, else the message itself. */
export function visibleError(message: string | undefined): string | undefined {
  if (!message) return undefined;
  if (isNoEngineError(message)) return undefined;
  return message;
}
