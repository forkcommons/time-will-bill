// The first page must stay under 400 KB (gzip): the entry, what it needs at once, and the fonts.
import { readFileSync, readdirSync } from "node:fs";
import { gzipSync } from "node:zlib";

const dist = process.argv[2] ?? "dist";
const html = readFileSync(`${dist}/index.html`, "utf8");
const wanted = [...html.matchAll(/(?:src|href)="\/(assets\/[^"]+\.(?:js|css))"/g)].map((m) => m[1]);
const fonts = readdirSync(`${dist}/assets`).filter((f) => f.endsWith(".woff2")).map((f) => `assets/${f}`);
let total = 0;
for (const file of ["index.html", ...wanted, ...fonts]) total += gzipSync(readFileSync(`${dist}/${file}`)).length;
console.log(`First page: ${(total / 1024).toFixed(0)} KB gzip (limit 400 KB)`);
if (total > 400 * 1024) process.exit(1);
