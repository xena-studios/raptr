// Writes the Tauri updater manifest for a release from its .sig files.
// usage: node updater-manifest.mjs <tag> <folder with the .sig files>
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const [tag, dir] = process.argv.slice(2);
if (!tag || !dir) throw new Error("usage: updater-manifest.mjs <tag> <sig folder>");
const base = `https://github.com/xena-studios/raptr/releases/download/${tag}`;

// Updater bundle -> Tauri's platform keys. The updater looks for
// `{os}-{arch}-{bundle type}` first, then `{os}-{arch}`: a .deb install must find the
// .deb (installed with pkexec, which asks for the password), not the AppImage.
const PLATFORMS = {
  "raptr-macos-arm64.app.tar.gz": ["darwin-aarch64"],
  "raptr-macos-x64.app.tar.gz": ["darwin-x86_64"],
  "raptr-windows-x64-setup.exe": ["windows-x86_64"],
  "raptr-linux-x64.AppImage": ["linux-x86_64-appimage", "linux-x86_64"],
  "raptr-linux-x64.deb": ["linux-x86_64-deb"],
};

const platforms = {};
for (const file of readdirSync(dir)) {
  const bundle = file.replace(/\.sig$/, "");
  for (const key of PLATFORMS[bundle] ?? []) {
    platforms[key] = { signature: readFileSync(join(dir, file), "utf8").trim(), url: `${base}/${bundle}` };
  }
}
if (Object.keys(platforms).length === 0) throw new Error("no known updater bundles in " + dir);

process.stdout.write(
  `${JSON.stringify(
    {
      version: tag.replace(/^v/, ""),
      notes: `https://github.com/xena-studios/raptr/releases/tag/${tag}`,
      pub_date: new Date().toISOString(),
      platforms,
    },
    null,
    2,
  )}\n`,
);
