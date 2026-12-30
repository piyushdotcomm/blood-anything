#!/usr/bin/env node
// textcli: the original CLI the whole-app front door demo ports to Blood.
// It calls the unit in src/textlib.ts.
import { slugify, countWords } from "./src/textlib.js";

const [cmd, ...rest] = process.argv.slice(2);

if (cmd === "slugify") {
  if (rest.length === 0) {
    console.error("usage: textcli slugify <text>");
    process.exit(2);
  }
  console.log(slugify(rest.join(" ")));
} else if (cmd === "count") {
  if (rest.length === 0) {
    console.error("usage: textcli count <text>");
    process.exit(2);
  }
  console.log(String(countWords(rest.join(" "))));
} else if (cmd === "--version") {
  console.log("textcli 0.1.0");
} else {
  console.error("usage: textcli <slugify|count> <text>");
  process.exit(2);
}
