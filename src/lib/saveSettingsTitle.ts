export function saveSettingsTitle(state: { hydrated: boolean; held: boolean; dirty: boolean; saving: boolean }): string {
  if (!state.hydrated) {
    return "Wait: the settings are still loading.";
  }
  if (state.saving) {
    return "Saving your changes…";
  }
  if (state.held) {
    return "Wait: another action is still running. Save works again when it ends.";
  }
  if (!state.dirty) {
    return "Nothing to save: no setting has changed";
  }
  return "Save your changes.";
}
