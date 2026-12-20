import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const page = readFileSync(
  new URL("./components/RuntimeSettings.svelte", import.meta.url),
  "utf8",
);
const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");

function buttonBlock() {
  const start = page.indexOf('class="save-settings-button"');
  assert.ok(start >= 0, 'page has no class="save-settings-button"');
  const end = page.indexOf("</button>", start);
  assert.ok(end > start, "save-settings button has no closing </button>");
  return page.slice(start, end);
}

test("save-settings ux 1: the button held only because nothing changed has the default cursor", () => {
  assert.ok(
    buttonBlock().includes(
      'class:nothing-to-save={hasHydratedSettings && !disabled && saveStatus !== "saving" && !isDirty}',
    ),
    "button block does not carry the nothing-to-save class",
  );
  const rule = ".settings-save-footer .save-settings-button.nothing-to-save:disabled {";
  const at = css.indexOf(rule);
  assert.ok(at >= 0, "app.css has no nothing-to-save:disabled rule");
  const body = css.slice(at, css.indexOf("}", at));
  assert.ok(body.includes("cursor: default"), "nothing-to-save rule does not set cursor: default");
  const heldAt = css.indexOf("button:disabled {");
  assert.ok(heldAt >= 0, "app.css has no button:disabled rule");
  const heldBody = css.slice(heldAt, css.indexOf("}", heldAt));
  assert.ok(heldBody.includes("cursor: not-allowed"), "button:disabled rule no longer sets cursor: not-allowed");
});

test("save-settings ux 2: the page gives the title his own save", () => {
  assert.ok(
    buttonBlock().includes('saving: saveStatus === "saving"'),
    'button block does not pass saving: saveStatus === "saving" to the title helper',
  );
});

test("save-settings ux 4: the footer status line has its text as its mouseover", () => {
  assert.ok(
    page.includes(
      "<span class={`settings-save-status ${visibleSaveStatus}`} title={footerStatusText}>{footerStatusText}</span>",
    ),
    "footer status span does not carry title={footerStatusText}",
  );
});

test("save-settings ux 6: during his own save the disabled button has the progress cursor", () => {
  assert.ok(
    buttonBlock().includes('class:saving-now={saveStatus === "saving"}'),
    'button block does not carry class:saving-now={saveStatus === "saving"}',
  );
  const rule = ".settings-save-footer .save-settings-button.saving-now:disabled {";
  const at = css.indexOf(rule);
  assert.ok(at >= 0, "app.css has no saving-now:disabled rule");
  const body = css.slice(at, css.indexOf("}", at));
  assert.ok(body.includes("cursor: progress"), "saving-now rule does not set cursor: progress");
});
