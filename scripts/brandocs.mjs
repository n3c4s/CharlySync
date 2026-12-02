// Retires the old product name from the docs. Paths that are really the repo
// slug (n3c4s/CharlySync) are rewritten too, since the repo is moving to
// n3c4s/sneakernet. Run with: node scripts/brandocs.mjs <files...>
import { readFileSync, writeFileSync } from "node:fs";

const RULES = [
  [/n3c4s\/CharlySync/g, "n3c4s/sneakernet"],
  [/Blackpixel Sync_/g, "SNEAKERNET__"],
  [/Blackpixel Sync\.app/g, "SNEAKERNET_.app"],
  [/BlackPixel Sync/g, "SNEAKERNET_"],
  [/Blackpixel Sync/g, "SNEAKERNET_"],
  [/web-blackpixel\.one-6366f1/g, "web-unsupported.one-ff1f8f"],
  [/https:\/\/blackpixel\.one/g, "https://unsupported.one"],
  [/\[Blackpixel\]/g, "[UNSUPPORTED_]"],
  [/blackpixel\.one/g, "unsupported.one"],
  [/~\/Blackpixel\//g, "~/Sneakernet/"],
  // The bundle now lands in the workspace target dir, not src-tauri's.
  [/src-tauri\/target\/release\/bundle/g, "target/release/bundle"],
];

for (const file of process.argv.slice(2)) {
  const before = readFileSync(file, "utf8");
  let after = before;
  for (const [pattern, replacement] of RULES) after = after.replace(pattern, replacement);
  if (after !== before) {
    writeFileSync(file, after);
    console.log(`rewrote ${file}`);
  }
}
