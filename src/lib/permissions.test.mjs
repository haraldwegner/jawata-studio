// 28h-bugfixes 1a (M1a): the Settings page's Permissions section edits the engine's one permission file and holds no copy of it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const page = readFileSync(new URL("./components/RuntimeSettings.svelte", import.meta.url), "utf8");
const api = readFileSync(new URL("./api/types.ts", import.meta.url), "utf8") + readFileSync(new URL("./api/port.ts", import.meta.url), "utf8");
const adapter = readFileSync(new URL("./api/tauriAdapter.ts", import.meta.url), "utf8");

test("the Settings page has a Permissions section with the three lists and a Save", () => {
  assert.match(page, /<summary[^>]*>Permissions<\/summary>/);
  for (const label of ["Allowed places", "Refused places", "Taken out of the shell"]) {
    assert.ok(page.includes(`>${label}</span>`), `no ${label} list`);
  }
  assert.ok(page.includes("Save permissions"), "no Save button");
});

test("the section reads the engine's file when it opens and writes it on Save", () => {
  assert.match(page, /on:toggle=\{\(event\) => event\.currentTarget\.open && loadPermissions\(\)\}/);
  assert.match(page, /await permissionsView\(\)/);
  assert.match(page, /await savePermissions\(/);
  assert.match(adapter, /this\.managed\("permissionsView", \{\}\)/);
  assert.match(adapter, /this\.managed\("savePermissions", \{ allow, deny, environment, shellWithoutHooks \}\)/);
});

test("the page carries the shell-without-hooks choice, saves it, and shows ask as the default", () => {
  assert.match(page, /let shellWithoutHooks(: string)? = "ask"/, "the default is not ask");
  assert.match(page, /value="ask"/);
  assert.match(page, /value="allow"/);
  assert.match(page, /await savePermissions\(lines\(allowText\), lines\(denyText\), lines\(environmentText\), shellWithoutHooks\)/);
  assert.match(api, /export function savePermissions\(allow: string\[\], deny: string\[\], environment: string\[\], shellWithoutHooks: string\)/);
});

test("no permission value is written into the page or its API: the file is the only copy", () => {
  for (const value of ["GITHUB_TOKEN", "_API_KEY", "/.ssh", "/.aws", "settings-security.xml", "/.cargo"]) {
    assert.ok(!page.includes(value), `the page holds the value ${value}`);
    assert.ok(!api.includes(value), `the API holds the value ${value}`);
  }
});

test("the lists are drawn like the app's other fields, and no sentence promises more than the check does", () => {
  const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");
  assert.match(css, /input,\r?\nselect,\r?\ntextarea \{\r?\n  width: 100%/);
  assert.ok(!page.includes("may read and change files only inside these"), "a path check was sold as a boundary");
  assert.ok(!page.includes("never sees these values"), "a command can set them again, so never is not true");
  assert.match(page, /not a sandbox/);
});
