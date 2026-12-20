export function saveSettingsTitle(state: { hydrated: boolean; held: boolean; dirty: boolean }): string {
  if (!state.hydrated) {
    return "Held while the settings load";
  }
  if (state.held) {
    return "Held while another action runs";
  }
  if (!state.dirty) {
    return "Nothing to save: no setting has changed";
  }
  return "Save the changed settings. A workspace uses them at its next start.";
}
