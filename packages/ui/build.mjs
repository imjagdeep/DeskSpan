// theme.css is the one place colours and radii are set (the same file is in
// every DeskLab app). This turns its variables into the same tokens for the
// Android and iOS apps:
//
//   node packages/ui/build.mjs          write the files
//   node packages/ui/build.mjs --check  fail if they are out of date (CI)

import { readFileSync, writeFileSync } from "node:fs";

const css = readFileSync(new URL("theme.css", import.meta.url), "utf8");

function block(selector) {
  const start = css.indexOf(`${selector} {`);
  if (start < 0) throw new Error(`theme.css has no ${selector} block`);
  const vars = {};
  for (const [, name, value] of css.slice(start, css.indexOf("}", start)).matchAll(/--([\w-]+):\s*([^;]+);/g)) vars[name] = value.trim();
  return vars;
}

/** "#rrggbb" or "rgba(r, g, b, a)" → [r, g, b, a 0..255] */
function colour(v) {
  const hex = /^#([0-9a-f]{6})$/i.exec(v);
  if (hex) return [0, 2, 4].map((i) => parseInt(hex[1].slice(i, i + 2), 16)).concat(255);
  const rgba = /^rgba\((\d+), (\d+), (\d+), ([\d.]+)\)$/.exec(v);
  if (rgba) return [+rgba[1], +rgba[2], +rgba[3], Math.round(+rgba[4] * 255)];
  return null;
}

const light = block("\n:root");
const dark = { ...light, ...block(':root[data-theme="dark"]') };
// What the phone and tablet screens use.
const NAMES = ["bg", "group", "well", "control-border", "text", "text-2", "text-3", "sep", "accent", "accent-text", "lime", "on-lime", "green", "green-soft", "orange", "orange-soft", "red"];
const camel = (s) => s.replace(/-(\w)/g, (_, c) => c.toUpperCase());
const colours = NAMES.map((n) => {
  const [l, d] = [colour(light[n]), colour(dark[n])];
  if (!l || !d) throw new Error(`--${n} isn't a plain colour: ${light[n]} / ${dark[n]}`);
  return { name: camel(n), l, d };
});
const px = (n) => parseInt(light[n], 10);
const radius = { control: px("radius"), card: px("radius-card") };

const hex = ([r, g, b, a]) => [a, r, g, b].map((n) => n.toString(16).padStart(2, "0")).join("").toUpperCase();
const note = "Made by packages/ui/build.mjs from theme.css. Don't edit.";

const files = {
  "tokens.json": JSON.stringify({ note, radius, colours: Object.fromEntries(colours.map((c) => [c.name, { light: `#${hex(c.l)}`, dark: `#${hex(c.d)}` }])) }, null, 2) + "\n",
  "../../apps/ios/DeskSpan/Theme.swift": `// ${note}

import SwiftUI

enum Theme {
${colours.map((c) => `    static let ${c.name} = dynamic(0x${hex(c.l)}, 0x${hex(c.d)})`).join("\n")}

    static let radius: CGFloat = ${radius.control}
    static let radiusCard: CGFloat = ${radius.card}

    private static func dynamic(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(uiColor: UIColor { traits in
            let v = traits.userInterfaceStyle == .dark ? dark : light
            let part = { (shift: UInt32) in CGFloat((v >> shift) & 0xFF) / 255 }
            return UIColor(red: part(16), green: part(8), blue: part(0), alpha: part(24))
        })
    }
}
`,
  "../../apps/android/app/src/main/java/app/deskspan/screen/ui/Tokens.kt": `// ${note}

package app.deskspan.screen.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

data class DeskColors(
${colours.map((c) => `    val ${c.name}: Color,`).join("\n")}
)

val LightColors = DeskColors(
${colours.map((c) => `    ${c.name} = Color(0x${hex(c.l)}),`).join("\n")}
)

val DarkColors = DeskColors(
${colours.map((c) => `    ${c.name} = Color(0x${hex(c.d)}),`).join("\n")}
)

val Radius = ${radius.control}.dp
val RadiusCard = ${radius.card}.dp
`,
};

const check = process.argv.includes("--check");
let stale = 0;
for (const [path, text] of Object.entries(files)) {
  const url = new URL(path, import.meta.url);
  if (!check) {
    writeFileSync(url, text);
    continue;
  }
  let now = "";
  try {
    now = readFileSync(url, "utf8").replace(/\r\n/g, "\n");
  } catch (e) {
    if (e.code !== "ENOENT") throw e;
  }
  if (now !== text) {
    console.error(`${path} is out of date: run "npm run tokens"`);
    stale++;
  }
}
if (stale) process.exit(1);
console.log(check ? "tokens are up to date" : `wrote ${Object.keys(files).length} files`);
