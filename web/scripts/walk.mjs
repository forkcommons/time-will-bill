// npm run walk: opens every page of every area, light, dark and 375 px wide.
// TWB_URL=http://127.0.0.1:port walks a running program (with TWB_USER and TWB_PASSWORD to sign in);
// a program that is new gets its first start through the screens, with that name and password and the
// setup link in TWB_SETUP_LINK (what `twb setup-link` prints).
// Then every src/areas/<area>/walk.ts makes the rows that the sample addresses need.
// without it, the screens are built and served with the pretend program on a free port.
// TWB_SHOTS=<directory> keeps a picture of every page.
// `npm run walk -- <area> <area>` walks only the pages of these areas. TWB_SIDE=<number>: pages side by side (4).
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import AxeBuilder from "@axe-core/playwright";
import { chromium } from "playwright";

let base = process.env.TWB_URL?.replace(/\/$/, "");
let server = null;
if (!base) {
  const built = spawnSync(process.execPath, ["node_modules/vite/bin/vite.js", "build", "--outDir", "dist-walk", "--logLevel", "warn"], { stdio: "inherit", env: { ...process.env, VITE_KIT: "1" } });
  if (built.status !== 0) process.exit(1);
  const { startMockServer } = await import("../mock/server.ts");
  server = await startMockServer("dist-walk");
  base = server.url;
}
const shots = process.env.TWB_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });

const WAYS = [
  { name: "light", theme: "light", viewport: { width: 1280, height: 850 } },
  { name: "dark", theme: "dark", viewport: { width: 1280, height: 850 } },
  { name: "phone", theme: "light", viewport: { width: 375, height: 760 } },
];
const only = process.argv.slice(2);
const SIDE = Number(process.env.TWB_SIDE ?? 4);
const failures = [];
const browser = await chromium.launch();

/** Every text that came from the server is data, not a text of the screens. */
function strings(value, out) {
  if (typeof value === "string") out.add(value);
  else if (value && typeof value === "object") Object.values(value).forEach((v) => strings(v, out));
}

/** Visible texts and labels that did not come from t() (which the walk marks with ⟦ ⟧). */
function untranslated(data) {
  const known = [...data].filter((s) => s.length > 1).sort((a, b) => b.length - a.length);
  const bare = (text) => {
    let rest = text;
    while (/⟦[^⟦⟧]*⟧/.test(rest)) rest = rest.replace(/⟦[^⟦⟧]*⟧/g, "");
    for (const s of known) rest = rest.split(s).join("");
    return /\p{L}{2,}/u.test(rest.replace(/Time Will Bill|Ctrl\+\w/g, "")) ? text.trim() : null;
  };
  const skip = "script, style, time, kbd, [data-fmt], [data-raw], [data-raw] *, [data-fmt] *, select[data-raw] *";
  const found = new Set();
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const parent = node.parentElement;
    if (!parent || parent.closest(skip) || !parent.checkVisibility()) continue;
    // An option of a list of currencies or time zones is a code.
    if (parent.tagName === "OPTION" && parent.value === node.textContent) continue;
    const text = bare(node.textContent ?? "");
    if (text) found.add(text);
  }
  for (const el of document.body.querySelectorAll("[aria-label], [placeholder], [title]:not(title), img[alt]")) {
    if (el.closest("[data-raw], [data-fmt]") || el.matches("[data-fmt]")) continue;
    for (const name of ["aria-label", "placeholder", "title", "alt"]) {
      const text = el.getAttribute(name) && bare(el.getAttribute(name));
      if (text) found.add(`${name}="${text}"`);
    }
  }
  return [...found];
}

async function visit(page, path, way, data) {
  const problems = [];
  const fail = (text) => problems.push(text);
  const onConsole = (m) => m.type() === "error" && fail(`console: ${m.text()}`);
  const onError = (e) => fail(`page error: ${e.message}`);
  // Leaving a page cuts what is still open (live updates); that is not a failure.
  const onFailed = (r) => !/ERR_ABORTED/.test(r.failure()?.errorText ?? "") && fail(`request failed: ${r.url()}`);
  const onResponse = async (r) => {
    if (r.status() >= 400) return fail(`reply ${r.status()}: ${new URL(r.url()).pathname}`);
    if (r.url().includes("/api/") && r.headers()["content-type"]?.includes("json")) strings(await r.json().catch(() => null), data);
  };
  page.on("console", onConsole).on("pageerror", onError).on("requestfailed", onFailed).on("response", onResponse);
  try {
    await page.goto(base + path);
    await page.locator("h1").first().waitFor({ timeout: 20000 });
    await page.waitForFunction(() => !document.querySelector(".loading:not([role=tabpanel] .loading)"), null, { timeout: 20000 });
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(150);
    for (const text of await page.evaluate(untranslated, [...data])) fail(`text without t(): ${text}`);
    const wide = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
    if (wide > 1) fail(`scrolls sideways by ${wide}px`);
    // The top bar must fit at every width, with all its buttons.
    const barWide = await page.evaluate(() => {
      const bar = document.querySelector(".topbar");
      if (!bar) return 0;
      const limit = document.documentElement.clientWidth;
      let worst = bar.scrollWidth - bar.clientWidth;
      for (const el of bar.querySelectorAll("*")) {
        if (!el.checkVisibility()) continue;
        const r = el.getBoundingClientRect();
        if (r.width === 0 && r.height === 0) continue;
        worst = Math.max(worst, Math.ceil(r.right - limit), Math.ceil(-r.left));
      }
      return Math.max(0, worst);
    });
    if (barWide > 1) fail(`top bar is ${barWide}px too wide`);
    const axe = await new AxeBuilder({ page }).analyze();
    for (const v of axe.violations.filter((v) => v.impact === "serious" || v.impact === "critical")) {
      fail(`axe ${v.id}: ${v.help} — ${v.nodes.slice(0, 3).map((n) => n.target.join(" ")).join("; ")}`);
    }
    if (shots) await page.screenshot({ path: `${shots}/${way.name}${path.replace(/\W+/g, "_") || "_"}.png`, fullPage: true });
  } catch (e) {
    fail(String(e.message ?? e).split("\n")[0]);
  }
  page.removeAllListeners();
  for (const problem of new Set(problems)) failures.push(`${way.name} ${path}: ${problem}`);
}

const credentials = () => ({ username: process.env.TWB_USER, password: process.env.TWB_PASSWORD });

async function signIn(context) {
  const reply = await context.request.post("/api/v1/auth/login", { headers: { "X-TWB": "1" }, data: credentials() });
  if (!reply.ok()) throw new Error(`Sign-in failed: ${reply.status()}`);
}

/** A new program: the setup pages in every way, then through them, then signing out and in again. */
async function firstStart() {
  const context = await browser.newContext({ baseURL: base });
  const page = await context.newPage();
  const state = await (await context.request.get("/api/v1/setup/state")).json();
  if (!state.needed) return context.close();
  if (!process.env.TWB_USER || !process.env.TWB_PASSWORD) throw new Error("A new program: give TWB_USER and TWB_PASSWORD for its first administrator.");
  for (const way of WAYS) {
    const looking = await browser.newContext({ viewport: way.viewport, reducedMotion: "reduce", baseURL: base });
    await looking.addInitScript((theme) => {
      localStorage.setItem("twb.pseudo", "1");
      localStorage.setItem("twb.theme", theme);
    }, way.theme);
    await visit(await looking.newPage(), "/setup", way, new Set());
    await looking.close();
  }
  const press = (name) => page.getByRole("button", { name, exact: true }).click();
  const password = page.locator('input[autocomplete="new-password"]');
  await page.goto("/");
  await page.waitForURL("**/setup");
  if (!process.env.TWB_SETUP_LINK) throw new Error("A new program: give TWB_SETUP_LINK, the line that `twb setup-link` prints.");
  // From here on: before this, the 401 that leads to the setup is meant to be.
  page.on("pageerror", (e) => failures.push(`first start: page error: ${e.message}`));
  page.on("console", (m) => m.type() === "error" && failures.push(`first start: console: ${m.text()}`));
  // Leave the page first: a change of the part after "#" alone loads nothing.
  await page.goto("about:blank");
  await page.goto(process.env.TWB_SETUP_LINK);
  await page.locator('input[autocomplete="organization"]').fill("Walk Office");
  // The code of the link is taken by itself and is gone from the address bar.
  if (new URL(page.url()).hash || (await page.getByRole("textbox").count()) !== 1) failures.push("first start: the code of the link was not taken");
  await press("Next");
  await page.locator('input[autocomplete="username"]').fill(process.env.TWB_USER);
  await password.nth(0).fill(process.env.TWB_PASSWORD);
  await password.nth(1).fill(process.env.TWB_PASSWORD);
  await press("Next");
  await press("Finish");
  // The optional fourth page after the three steps may be done later.
  const later = page.getByRole("button", { name: "Later", exact: true });
  await Promise.race([
    page.waitForURL((url) => url.pathname === "/"),
    later.waitFor({ state: "visible", timeout: 20000 }),
  ]);
  if (await later.isVisible().catch(() => false)) {
    // The optional page is there; its choices can be done later.
    await page.getByRole("heading", { name: "A few more choices" }).waitFor({ timeout: 5000 });
    if (shots) await page.screenshot({ path: `${shots}/first_start_optional.png`, fullPage: true });
    await later.click();
  }
  await page.waitForURL((url) => url.pathname === "/");
  await page.getByText("Walk Office").first().waitFor();
  await context.clearCookies();
  await page.goto("/sign-in");
  await page.locator('input[autocomplete="username"]').fill(process.env.TWB_USER);
  await page.locator('input[autocomplete="current-password"]').fill(process.env.TWB_PASSWORD);
  await press("Sign in");
  await page.waitForURL((url) => url.pathname === "/");
  await page.locator("h1").first().waitFor();
  console.log("First start and sign-in done through the screens.");
  await context.close();
}

/** The rows that the sample addresses of the routes point at. */
async function seed() {
  const context = await browser.newContext({ baseURL: base });
  if (process.env.TWB_USER) await signIn(context);
  const post = (path, data) => context.request.post(path, { headers: { "X-TWB": "1" }, data });
  // When only some areas are walked, only the rows of their sample addresses are made.
  const areas = only.length ? only : readdirSync("src/areas");
  for (const area of areas) {
    if (existsSync(`src/areas/${area}/walk.ts`)) await (await import(`../src/areas/${area}/walk.ts`)).seed(post);
  }
  await context.close();
}

try {
  if (!server) {
    await firstStart();
    await seed();
  }
  let paths = [];
  for (const way of WAYS) {
    const context = await browser.newContext({ viewport: way.viewport, reducedMotion: "reduce", baseURL: base });
    await context.addInitScript((theme) => {
      localStorage.setItem("twb.pseudo", "1");
      localStorage.setItem("twb.theme", theme);
    }, way.theme);
    if (process.env.TWB_USER) await signIn(context);
    if (!paths.length) {
      const page = await context.newPage();
      await page.goto(`${base}/`);
      await page.locator("h1").first().waitFor();
      paths = await page.evaluate(() => window.twbRoutes);
      paths = [...paths, "/sign-in"];
      if (only.length) {
        // A route is written in the index.ts of its area, as its path or as its sample.
        const text = only.map((area) => readFileSync(`src/areas/${area}/index.ts`, "utf8")).join("\n");
        paths = paths.filter((path) => text.includes(`"${path}"`));
      }
      for (const path of paths.filter((path) => path.includes(":"))) failures.push(`${path}: the route needs a "sample" address`);
      paths = paths.filter((path) => !path.includes(":"));
      await page.close();
    }
    const left = [...paths];
    await Promise.all(Array.from({ length: SIDE }, async () => {
      const page = await context.newPage();
      const data = new Set();
      for (let path = left.shift(); path !== undefined; path = left.shift()) await visit(page, path, way, data);
      await page.close();
    }));
    if (server) {
      const page = await context.newPage();
      const data = new Set();
      await context.request.post("/api/v1/mock", { headers: { "X-TWB": "1" }, data: { setup_needed: true } });
      await visit(page, "/setup", way, data);
      await context.request.post("/api/v1/mock", { headers: { "X-TWB": "1" }, data: { setup_needed: false } });
    }
    await context.close();
  }
  console.log(`Walked ${paths.length + (server ? 1 : 0)} pages in ${WAYS.length} ways.`);
} finally {
  await browser.close();
  server?.close();
}
if (failures.length) {
  console.error(`${failures.length} failures:\n${failures.join("\n")}`);
  process.exit(1);
}
console.log("No failures.");
