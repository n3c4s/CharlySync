// One-shot migration from the old slate/rounded look to the UNSUPPORTED_
// tokens. Kept in-tree so the mapping that produced the diff is auditable.
// Run with: node scripts/brandify.mjs <files...>
import { readFileSync, writeFileSync } from "node:fs";

const PALETTE = "slate|gray|zinc|neutral|emerald|rose|amber|sky|blue|indigo|green|red|teal|orange";

// The semantic tokens already flip with the theme, so every `dark:` override
// of a palette colour is now noise. `[a-z:-]*?` swallows both the extra
// variants (`dark:hover:`) and the utility prefix (`bg-`).
const DROP_DARK = new RegExp(`\\bdark:[a-z:-]*?(?:${PALETTE})-\\d+(?:\\/[\\d.]+)?`, "g");
const DROP_DARK_WHITE = /\bdark:[a-z:-]*?(?:bg|text|border)-(?:white|black)(?:\/[\d.]+)?/g;

// Same story for the brand tokens: they already resolve per theme.
const SEMANTIC = "spray|term|warn|cyan|ink|paper|fg|bg|surface|line";
const DROP_DARK_SEMANTIC = new RegExp(
  `\\bdark:[a-z:-]*?(?:${SEMANTIC})(?:-[a-z0-9]+)*(?:\\/[\\d.]+)*`,
  "g",
);

const RULES = [
  // Text
  [/\btext-slate-(?:900|950|800|700)\b/g, "text-fg"],
  [/\btext-slate-600\b/g, "text-fg-dim"],
  [/\btext-slate-(?:500|400)\b/g, "text-fg-mute"],
  [/\btext-slate-(?:300|200|100|50)\b/g, "text-fg-dim"],

  // Surfaces
  [/\bbg-white\b(?!\/)/g, "bg-surface"],
  [/\bbg-slate-50\b/g, "bg-surface"],
  [/\bbg-slate-(?:100|200|300)\b/g, "bg-surface-2"],
  [/\bbg-slate-(?:800|900)\b/g, "bg-surface"],
  [/\bbg-slate-950\b/g, "bg-bg"],
  [/\bbg-slate-(?:700|600)\b/g, "bg-surface-2"],

  // Lines
  [/\bborder-slate-\d+\b/g, "border-line"],
  [/\bdivide-slate-\d+\b/g, "divide-line"],
  [/\bplaceholder-slate-\d+\b/g, "placeholder-fg-mute"],
  [/\bring-slate-\d+\b/g, "ring-line"],

  // Accents collapse onto the brand's four signal colours. Gradient stops are
  // left alone: the few surfaces that use them are being redrawn by hand.
  [/\b(text|bg|border|ring|fill|stroke)-(?:emerald|green|teal)-\d+\b/g, "$1-term"],
  [/\b(text|bg|border|ring|fill|stroke)-(?:rose|red)-\d+\b/g, "$1-spray"],
  [/\b(text|bg|border|ring|fill|stroke)-(?:amber|orange)-\d+\b/g, "$1-warn"],
  [/\b(text|bg|border|ring|fill|stroke)-(?:sky|blue|indigo)-\d+\b/g, "$1-cyan"],

  // `bg-spray/100/10` and friends: leftovers from an earlier search-replace
  // that Tailwind silently drops as invalid.
  [/-spray\/100\b/g, "-spray"],

  // Nothing is rounded and nothing is soft.
  [/\brounded(?:-[a-z0-9]+)*(?=\s|"|'|`|$)/g, ""],
  [/\bshadow-(?:sm|md|lg|xl|2xl|inner)\b/g, ""],
  [/\bshadow-\[[^\]]*\]/g, ""],
  [/\bbackdrop-blur(?:-[a-z]+)?\b/g, ""],

  // Hairlines become the 2px stencil rule.
  [/\bborder(?=\s|"|'|`|$)/g, "border-2"],
  [/\bborder-([trblxy])(?=\s|"|'|`|$)/g, "border-$1-2"],
];

let touched = 0;
for (const file of process.argv.slice(2)) {
  const before = readFileSync(file, "utf8");
  let after = before
    .replace(DROP_DARK, "")
    .replace(DROP_DARK_WHITE, "")
    .replace(DROP_DARK_SEMANTIC, "");
  for (const [pattern, replacement] of RULES) after = after.replace(pattern, replacement);
  // Tidy the gaps the deletions left behind, but only inside strings that are
  // unambiguously class lists -- collapsing spaces in prose would change what
  // the user reads.
  const CLASSY = /(?:^|\s)(?:flex|grid|block|hidden|absolute|relative|truncate|(?:text|bg|border|h|w|p|m|px|py|pt|pb|pl|pr|mx|my|mt|mb|ml|mr|gap|min|max|items|justify|font|tracking|leading|shrink|grow|space|overflow|opacity|animate|transition|ring|shadow|inset|top|left|right|bottom|z|cursor|place|whitespace|divide|col|row)-)/;
  after = after.replace(/(["'`])([^"'`\n]*)\1/g, (match, quote, body) => {
    if (!CLASSY.test(body)) return match;
    const tidy = body.replace(/\s+/g, " ").trim();
    return tidy === body ? match : quote + tidy + quote;
  });
  if (after !== before) {
    writeFileSync(file, after);
    touched += 1;
    console.log(`rewrote ${file}`);
  }
}
console.log(`${touched} file(s) changed`);
