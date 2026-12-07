import { build } from "esbuild";
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";

const result = await build({
  entryPoints: ["editor.js"],
  outfile: "editor.bundle.js",
  bundle: true,
  format: "iife",
  globalName: "RelayEditor",
  minify: true,
  metafile: true,
});
const roots = new Set(
  Object.keys(result.metafile.inputs)
    .filter((file) => file.startsWith("node_modules/"))
    .map((file) => file.match(/^node_modules\/(?:@[^/]+\/)?[^/]+/)[0]),
);
const notices = await Promise.all(
  [...roots]
    .sort()
    .map(
      async (root) =>
        `${root.slice(13)}\n${await readFile(path.join(root, "LICENSE"), "utf8")}`,
    ),
);
await writeFile(
  "editor.bundle.js",
  `/*\n${notices.join("\n").replaceAll("*/", "* /")}\n*/\n` +
    (await readFile("editor.bundle.js", "utf8")),
);
