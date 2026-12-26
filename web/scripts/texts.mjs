// npm run texts: the texts that a language file does not have yet.
//   --quiet            only count them
//   --write            add them to the files with an empty value (empty shows the English text)
//   --po <directory>   take translations of the old program (<directory>/<code>/LC_MESSAGES/messages.po)
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import ts from "typescript";

function files(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(dir, e.name)) : /(?<!\.test)\.tsx?$/.test(e.name) ? [join(dir, e.name)] : []));
}

/** Singular text to its plural (or null). */
export function collect(paths) {
  const texts = new Map();
  for (const path of paths) {
    const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true);
    const visit = (node) => {
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && ["t", "tn", "msg"].includes(node.expression.text)) {
        const [one, other] = node.arguments;
        if (one && ts.isStringLiteralLike(one)) texts.set(one.text, node.expression.text === "tn" && other && ts.isStringLiteralLike(other) ? other.text : (texts.get(one.text) ?? null));
      }
      ts.forEachChild(node, visit);
    };
    visit(source);
  }
  return texts;
}

/** The entries of a gettext file: msgid to translation (plural forms as a list). */
function readPo(path) {
  const out = new Map();
  for (const block of readFileSync(path, "utf8").replace(/\r/g, "").split("\n\n")) {
    if (/^#,.*fuzzy/m.test(block)) continue;
    const entry = {};
    let key = "";
    for (const line of block.split("\n")) {
      const m = /^(msgid|msgid_plural|msgstr(?:\[\d\])?)?\s*(".*")$/.exec(line);
      if (!m) continue;
      key = m[1] ?? key;
      entry[key] = (entry[key] ?? "") + JSON.parse(m[2]);
    }
    if (!entry.msgid) continue;
    const forms = Object.keys(entry).filter((k) => k.startsWith("msgstr[")).sort().map((k) => entry[k]);
    out.set(entry.msgid, forms.length ? forms : entry.msgstr);
  }
  return out;
}

/** gettext writes %(name)s, the screens write {name}. */
const braces = (text) => text.replace(/%\((\w+)\)[sd]/g, "{$1}").replace(/%%/g, "%");
const RULES = { ar: ["zero", "one", "two", "few", "many", "other"], he: ["one", "two", "other"] };

const args = process.argv.slice(2);
const po = args.includes("--po") ? args[args.indexOf("--po") + 1] : null;
const write = args.includes("--write") || po !== null;
const texts = collect(files("src").filter((f) => !f.endsWith("KitPage.tsx")));

for (const name of readdirSync("src/lang").filter((f) => f.endsWith(".json"))) {
  const code = name.slice(0, -5);
  const path = join("src/lang", name);
  const have = JSON.parse(readFileSync(path, "utf8"));
  const poFile = po && join(po, code === "no" ? "nb" : code, "LC_MESSAGES", "messages.po");
  if (poFile && existsSync(poFile)) {
    const old = readPo(poFile);
    for (const [one, other] of texts) {
      if (have[one]) continue;
      const found = old.get(one) ?? old.get(one.replace(/\{(\w+)\}/g, "%($1)s"));
      if (other === null && typeof found === "string" && found) have[one] = braces(found);
      else if (other !== null && Array.isArray(found) && found.every(Boolean)) {
        const rules = RULES[code] ?? ["one", "other"];
        have[one] = Object.fromEntries(rules.map((rule, i) => [rule, braces(found[Math.min(i, found.length - 1)])]));
      }
    }
  }
  const missing = [...texts.keys()].filter((key) => !have[key]);
  console.log(`${code}: ${missing.length} of ${texts.size} texts missing`);
  if (!args.includes("--quiet")) missing.forEach((m) => console.log(`  ${JSON.stringify(m)}`));
  if (write) {
    for (const key of missing) have[key] ??= "";
    const sorted = Object.fromEntries(Object.entries(have).sort(([a], [b]) => a.localeCompare(b)));
    writeFileSync(path, JSON.stringify(sorted, null, 1) + "\n");
  }
}
