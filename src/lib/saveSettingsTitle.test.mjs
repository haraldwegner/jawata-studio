import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const TITLE_NOTHING = "Nothing to save: no setting has changed";
const TITLE_HELD_LOAD = "Wait: the settings are still loading.";
const TITLE_HELD_OTHER = "Wait: another action is still running. Save works again when it ends.";
const TITLE_CHANGED = "Save your changes.";

test("save-settings title A: nothing changed", async () => {
  const { saveSettingsTitle } = await import("./saveSettingsTitle.ts");
  assert.equal(
    saveSettingsTitle({ hydrated: true, held: false, dirty: false }),
    TITLE_NOTHING,
  );
});

test("save-settings title B: held by a reason", async () => {
  const { saveSettingsTitle } = await import("./saveSettingsTitle.ts");
  assert.equal(
    saveSettingsTitle({ hydrated: false, held: false, dirty: false }),
    TITLE_HELD_LOAD,
  );
  assert.equal(
    saveSettingsTitle({ hydrated: false, held: true, dirty: true }),
    TITLE_HELD_LOAD,
  );
  assert.equal(
    saveSettingsTitle({ hydrated: true, held: true, dirty: false }),
    TITLE_HELD_OTHER,
  );
  assert.equal(
    saveSettingsTitle({ hydrated: true, held: true, dirty: true }),
    TITLE_HELD_OTHER,
  );
});

test("save-settings title C: changed", async () => {
  const { saveSettingsTitle } = await import("./saveSettingsTitle.ts");
  const titles = [TITLE_NOTHING, TITLE_HELD_LOAD, TITLE_HELD_OTHER, TITLE_CHANGED];
  assert.equal(
    saveSettingsTitle({ hydrated: true, held: false, dirty: true }),
    TITLE_CHANGED,
  );
  for (const title of titles) {
    assert.ok(!title.includes("Persist"), `title contains "Persist": ${title}`);
    assert.ok(!title.includes("to disk"), `title contains "to disk": ${title}`);
  }
});

test("save-settings title D: page wiring", () => {
  const page = readFileSync(
    new URL("./components/RuntimeSettings.svelte", import.meta.url),
    "utf8",
  );
  const start = page.indexOf('class="save-settings-button"');
  assert.ok(start >= 0, 'page has no class="save-settings-button"');
  const end = page.indexOf("</button>", start);
  assert.ok(end > start, "save-settings button has no closing </button>");
  const block = page.slice(start, end);
  assert.ok(
    block.includes(
      'title={saveSettingsTitle({ held: disabled, hydrated: hasHydratedSettings, dirty: isDirty, saving: saveStatus === "saving" })}',
    ),
    "button block does not carry the saveSettingsTitle title",
  );
  assert.ok(
    page.includes('import { saveSettingsTitle } from "../saveSettingsTitle";'),
    "page does not import saveSettingsTitle",
  );
  assert.ok(!page.includes("Persist all settings"), "page still says Persist all settings");
  assert.ok(!page.includes("to disk"), "page still says to disk");
});

test("save-settings ux 2: during his own save the title says Saving your changes…", async () => {
  const { saveSettingsTitle } = await import("./saveSettingsTitle.ts");
  assert.equal(
    saveSettingsTitle({ hydrated: true, held: true, dirty: true, saving: true }),
    "Saving your changes…",
  );
  assert.equal(
    saveSettingsTitle({ hydrated: true, held: false, dirty: false, saving: true }),
    "Saving your changes…",
  );
});

test("save-settings ux 2: for a real other action the title says to wait", async () => {
  const { saveSettingsTitle } = await import("./saveSettingsTitle.ts");
  const wait = "Wait: another action is still running. Save works again when it ends.";
  for (const dirty of [true, false]) {
    const title = saveSettingsTitle({ hydrated: true, held: true, dirty, saving: false });
    assert.equal(title, wait);
    assert.ok(!title.includes("Held while"), `title contains "Held while": ${title}`);
  }
});

test("save-settings ux 3: the changed and free title is Save your changes.", async () => {
  const { saveSettingsTitle } = await import("./saveSettingsTitle.ts");
  const title = saveSettingsTitle({ hydrated: true, held: false, dirty: true, saving: false });
  assert.equal(title, "Save your changes.");
  assert.ok(!title.includes("workspace"), `title contains "workspace": ${title}`);
});
