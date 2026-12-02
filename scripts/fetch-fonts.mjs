// Vendors the brand faces into the bundle. A sync tool is expected to work on
// a plane and on a show site with no uplink, so it must not fetch its own
// typography from a CDN at startup. Only the latin subsets are kept -- the UI
// ships in Spanish and English.
// Run with: node scripts/fetch-fonts.mjs
import { mkdirSync, writeFileSync } from "node:fs";

const UA =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";
// Weight *ranges*, not discrete weights: these are variable fonts, and asking
// for `400;500;600` makes Google emit three @font-face blocks pointing at the
// same file.
const SRC =
  "https://fonts.googleapis.com/css2?family=Archivo:wdth,wght@62..125,400..900" +
  "&family=Inter:wght@400..700&family=JetBrains+Mono:wght@400..700" +
  "&family=Permanent+Marker&display=swap";

const OUT_DIR = "src/assets/fonts";
const KEEP = new Set(["latin", "latin-ext"]);

const css = await (await fetch(SRC, { headers: { "User-Agent": UA } })).text();

// google serves `/* subset */ @font-face { ... }` pairs; split on the comment.
const blocks = css
  .split(/\/\*\s*([a-z-]+)\s*\*\//i)
  .slice(1)
  .reduce((acc, part, i, all) => {
    if (i % 2 === 0) acc.push({ subset: part, body: all[i + 1] ?? "" });
    return acc;
  }, []);

mkdirSync(OUT_DIR, { recursive: true });
const out = [
  "/* Vendored from Google Fonts by scripts/fetch-fonts.mjs. Do not hand-edit. */",
];
let saved = 0;

for (const { subset, body } of blocks) {
  if (!KEEP.has(subset)) continue;
  const url = body.match(/https:\/\/[^)]+\.woff2/)?.[0];
  const family = body.match(/font-family:\s*'([^']+)'/)?.[1];
  if (!url || !family) continue;

  const slug = `${family.toLowerCase().replace(/\s+/g, "-")}-${subset}.woff2`;
  const bytes = Buffer.from(await (await fetch(url)).arrayBuffer());
  writeFileSync(`${OUT_DIR}/${slug}`, bytes);
  saved += 1;
  console.log(`${slug}  ${(bytes.length / 1024).toFixed(0)} KiB`);

  out.push(body.replace(/url\([^)]+\)/, `url("./fonts/${slug}")`).trim());
}

writeFileSync("src/assets/fonts.css", out.join("\n\n") + "\n");
console.log(`\n${saved} file(s) -> ${OUT_DIR}, stylesheet -> src/assets/fonts.css`);
