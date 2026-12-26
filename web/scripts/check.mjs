// npm run check -- <area>: types, lint and the tests of the kit, the frame and that area.
// Without an area: of all areas.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";

const named = process.argv.slice(2);
const areas = named.length ? named : readdirSync("src/areas");
for (const area of areas) {
  if (!existsSync(`src/areas/${area}`)) {
    console.error(`No screens in src/areas/${area}. There are: ${readdirSync("src/areas").join(", ")}`);
    process.exit(1);
  }
}
const folders = ["src/kit", "src/app", "mock", ...areas.map((a) => `src/areas/${a}`)];
const run = (name, args) => {
  console.log(`— ${name}`);
  const done = spawnSync(process.execPath, args, { stdio: "inherit" });
  if (done.status !== 0) process.exit(done.status ?? 1);
};
run("types", ["node_modules/typescript/bin/tsc", "-p", "tsconfig.json"]);
run("lint", ["node_modules/eslint/bin/eslint.js", ...folders, "src/main.tsx", "--max-warnings", "0"]);
run("tests", ["node_modules/vitest/vitest.mjs", "run", ...folders.map((f) => `${f}/`)]);
