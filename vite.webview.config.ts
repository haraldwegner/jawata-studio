// Sprint 28l S7r step 6: the build of the studio's webview page (src/webviewPage.ts) into one script and one style
// sheet, for scripts/build-webview-page.sh. Beside them it writes MODULES.txt, the studio source files and the packages
// the bundle holds, and THIRD-PARTY-LICENSES.txt, the licence text of every package it holds, so the host ships the
// licences of exactly what it ships.
import { defineConfig, type Plugin } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { existsSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";

const root = __dirname;

function packageOf(id: string): string | null {
  const at = id.lastIndexOf(`${sep}node_modules${sep}`);
  if (at < 0) return null;
  const rest = id.slice(at + `${sep}node_modules${sep}`.length).split(sep);
  return rest[0].startsWith("@") ? `${rest[0]}/${rest[1]}` : rest[0];
}

function licenceText(dir: string): string {
  for (const name of ["LICENSE", "LICENSE.md", "LICENSE.txt", "LICENCE", "license", "license.md"]) {
    const file = join(dir, name);
    if (existsSync(file)) return readFileSync(file, "utf8");
  }
  return "(no licence file in the package)";
}

function bundleRecord(): Plugin {
  return {
    name: "jawata-bundle-record",
    generateBundle(_options, bundle) {
      const sources = new Set<string>();
      const packages = new Set<string>();
      for (const chunk of Object.values(bundle)) {
        if (chunk.type !== "chunk") continue;
        for (const id of Object.keys(chunk.modules)) {
          const clean = id.split("?")[0];
          const pkg = packageOf(clean);
          if (pkg) packages.add(pkg);
          else if (clean.startsWith(root + sep)) sources.add(relative(root, clean).split(sep).join("/"));
        }
      }
      const sortedPackages = [...packages].sort();
      this.emitFile({
        type: "asset",
        fileName: "MODULES.txt",
        source: [...[...sources].sort(), ...sortedPackages.map((p) => `package ${p}`)].join("\n") + "\n",
      });
      const texts = sortedPackages.map((pkg) => {
        const dir = join(root, "node_modules", ...pkg.split("/"));
        const meta = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
        return `== ${pkg} ${meta.version ?? ""} (${meta.license ?? "licence not named"})\n\n${licenceText(dir)}`;
      });
      this.emitFile({ type: "asset", fileName: "THIRD-PARTY-LICENSES.txt", source: texts.join("\n\n") + "\n" });
    },
  };
}

export default defineConfig({
  plugins: [svelte(), bundleRecord()],
  clearScreen: false,
  build: {
    outDir: process.env.JAWATA_PAGE_OUT ?? "dist-webview",
    emptyOutDir: true,
    cssCodeSplit: false,
    lib: {
      entry: join(root, "src/webviewPage.ts"),
      formats: ["iife"],
      name: "jawataStudioScreens",
      fileName: () => "screens-page.js",
      cssFileName: "screens-page",
    },
  },
});
