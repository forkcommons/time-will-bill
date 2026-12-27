// npm run walk: opens every page of every area, light, dark and 375 px wide.
// TWB_URL=http://127.0.0.1:port walks a running program (with TWB_USER and TWB_PASSWORD to sign in);
// a program that is new gets its first start through the screens, with that name and password and the
// setup link in TWB_SETUP_LINK (what `twb setup-link` prints).
// Then every src/areas/<area>/walk.ts makes the rows that the sample addresses need, on top of one
// shared office made through the public API. With a member (few rights) it opens every page too, and
// with a client it opens the client pages. Each page is checked for failed requests, console errors,
// text without t(), sideways scroll, axe faults, links to pages that exist and buttons that work.
// without TWB_URL, the screens are built and served with the pretend program on a free port.
// TWB_SHOTS=<directory> keeps a picture of every page.
// `npm run walk -- <area> <area>` walks only the pages of these areas. TWB_SIDE=<number>: pages side by side (4).
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync } from "node:fs";
import AxeBuilder from "@axe-core/playwright";
import { chromium } from "playwright";
import { MEMBER, PORTAL, makeOffice } from "./walk-office.mjs";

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
const skippedButtons = [];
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

const waitLoaded = (page) =>
  page.waitForFunction(() => !document.querySelector(".loading:not([role=tabpanel] .loading)"), null, { timeout: 20000 });

/** Waits for the heading; when there is none, says why (an error box or an endless wheel). */
async function settle(page) {
  try {
    await page.locator("h1").first().waitFor({ timeout: 20000 });
  } catch (e) {
    const state = await page
      .evaluate(() => {
        const error = document.querySelector(".error-box[role=alert]")?.textContent?.trim();
        const loading = !!document.querySelector(".loading:not([role=tabpanel] .loading)");
        const heading = document.querySelector("h1")?.textContent?.trim();
        return { error, loading, heading };
      })
      .catch(() => ({}));
    if (state.error) throw new Error(`no heading, error box: ${state.error.split("\n")[0]}`);
    if (state.loading) throw new Error("endless wheel: still loading after 20s");
    if (state.heading) return;
    throw e;
  }
  await waitLoaded(page);
}

/** Internal page links of the page (no API files, no anchors outside the office). */
async function linksOf(page) {
  return page.evaluate(() => {
    const out = new Set();
    for (const a of document.querySelectorAll("a[href]")) {
      if (!a.checkVisibility()) continue;
      const raw = a.getAttribute("href") ?? "";
      if (!raw || raw.startsWith("#") || /^(mailto|tel|javascript|data):/i.test(raw)) continue;
      let url;
      try {
        url = new URL(raw, location.href);
      } catch {
        continue;
      }
      if (url.origin !== location.origin) continue;
      if (url.pathname.startsWith("/api/")) continue;
      if (url.pathname === location.pathname && url.search === location.search) continue;
      out.add(url.pathname + url.search);
    }
    return [...out];
  });
}

/** One page that opens a link and says whether it leads to a page (not "Page not found"). */
function linkChecker(context) {
  const cache = new Map();
  let page = null;
  let queue = Promise.resolve();
  const run = async (target) => {
    if (cache.has(target)) return cache.get(target);
    if (!page || page.isClosed()) page = await context.newPage();
    let ok = false;
    try {
      await page.goto(base + target);
      await settle(page);
      await page.evaluate(() => document.fonts.ready);
      const h1 = ((await page.locator("h1").first().innerText()) ?? "").trim();
      const broken = await page.locator(".error-box[role=alert]").count();
      ok = !/^Page not found$/i.test(h1) && !/^Something went wrong$/i.test(h1) && broken === 0;
    } catch {
      ok = false;
    }
    cache.set(target, ok);
    return ok;
  };
  return {
    check(target) {
      const next = queue.then(() => run(target), () => run(target));
      queue = next.catch(() => {});
      return next;
    },
    close: () => page?.close(),
  };
}

const SKIP_BUTTON =
  /\b(delete|remove|send|submit|save|create|add|update|apply|approve|reject|pay|cancel|archive|restore|erase|invite|upload|import|export|download|generate|sync|start|stop|reset|confirm|duplicate|reissue|write|void|accept|convert|acknowledge|assign|deactivate|activate|sign out|log out|sign in|refresh|reload|try again|copy|paste|undo|redo|clear|mark|run|test|connect|disconnect|recalculate|resend|print|preview|close)\b/i;

/** Reads what a click changed: a dialog, a menu, another address, or other visible content. */
const snapshot = (page) =>
  page.evaluate(() => {
    const visible = (el) => !!el.checkVisibility();
    const opened = [...document.querySelectorAll("[role=dialog], dialog[open], [role=menu], [role=listbox], .overlay, .popover, .modal, .dialog")].filter(visible).length;
    return { href: location.href, opened, text: document.body.innerText.length, expanded: document.querySelectorAll("[aria-expanded=true]").length };
  });

/** Clicks the safe buttons of the page: each must open something; the others are listed. */
async function checkButtons(page, path, way, mode) {
  const done = new Set();
  for (let round = 0; round < 40; round += 1) {
    const buttons = await page.evaluate(() =>
      [...document.querySelectorAll("button")].map((b, i) => ({
        i,
        text: (b.innerText || "").trim().replace(/\s+/g, " "),
        name: (b.getAttribute("aria-label") || b.getAttribute("title") || "").trim(),
        disabled: b.disabled || b.getAttribute("aria-disabled") === "true",
        title: (b.getAttribute("title") || "").trim(),
        described: (() => {
          const ids = (b.getAttribute("aria-describedby") || "").split(/\s+/).filter(Boolean);
          return ids.map((id) => document.getElementById(id)?.textContent?.trim() || "").join(" ").trim();
        })(),
        visible: !!b.checkVisibility(),
      })),
    );
    const next = buttons.find((b) => b.visible && !done.has(`${b.i}:${b.text}:${b.name}`));
    if (!next) break;
    const key = `${next.i}:${next.text}:${next.name}`;
    done.add(key);
    const label = next.text || next.name || `button ${next.i}`;
    if (next.disabled) {
      const reason = next.title || next.described || "";
      if (!reason) failures.push(`${way} ${path}: button "${label}" is switched off without a reason`);
      continue;
    }
    if (SKIP_BUTTON.test(label)) {
      skippedButtons.push(`${way} ${path}: ${label}`);
      continue;
    }
    const before = await snapshot(page);
    try {
      await page.locator("button").nth(next.i).click({ timeout: 2500 });
    } catch {
      // A covered or detached button is a fault of the page, not a pass.
      const now = await snapshot(page);
      if (now.href === before.href && now.opened === before.opened && now.text === before.text && now.expanded === before.expanded) {
        failures.push(`${way} ${path}: button "${label}" could not be clicked`);
      }
      continue;
    }
    await page.waitForTimeout(200);
    const after = await snapshot(page);
    const opened = after.href !== before.href || after.opened !== before.opened || after.expanded !== before.expanded || after.text !== before.text;
    if (!opened) {
      failures.push(`${way} ${path}: button "${label}" opens nothing`);
    }
    if (after.href !== before.href) {
      // It went somewhere: the rest of the buttons belong to the old page.
      await page.goto(base + path);
      await settle(page);
      break;
    }
    // Close what the button opened.
    await page.keyboard.press("Escape").catch(() => {});
    await page.waitForTimeout(80);
    const open = await page.locator("[role=dialog], dialog[open], .overlay").filter({ visible: true }).count().catch(() => 0);
    if (open > before.opened) {
      const close = page
        .locator("[role=dialog] button, dialog button, .overlay button")
        .filter({ hasText: /^(Close|Cancel|Done|×|✕)$/i })
        .first();
      if (await close.count().catch(() => 0)) await close.click({ timeout: 1500 }).catch(() => {});
      await page.keyboard.press("Escape").catch(() => {});
      await page.waitForTimeout(80);
    }
    void mode;
  }
}

async function visit(page, path, way, data, opts = {}) {
  const problems = [];
  const fail = (text) => problems.push(text);
  const mode = opts.mode ?? "admin";
  const expected = opts.expected ?? (() => false);
  const onConsole = (m) => m.type() === "error" && fail(`console: ${m.text()}`);
  const onError = (e) => fail(`page error: ${e.message}`);
  // Leaving a page cuts what is still open (live updates); that is not a failure.
  const onFailed = (r) => !/ERR_ABORTED/.test(r.failure()?.errorText ?? "") && fail(`request failed: ${r.url()}`);
  const onResponse = async (r) => {
    if (r.status() >= 400) {
      if (!expected(r.status(), new URL(r.url()).pathname)) return fail(`reply ${r.status()}: ${new URL(r.url()).pathname}`);
      return;
    }
    if (r.url().includes("/api/") && r.headers()["content-type"]?.includes("json")) strings(await r.json().catch(() => null), data);
  };
  page.on("console", onConsole).on("pageerror", onError).on("requestfailed", onFailed).on("response", onResponse);
  let links = [];
  try {
    await page.goto(base + path);
    await settle(page);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(150);
    if (mode === "member" || mode === "client") {
      const state = await page.evaluate(() => ({
        heading: document.querySelector("h1")?.textContent?.trim() ?? "",
        error: document.querySelector(".error-box[role=alert]")?.textContent?.trim() ?? "",
      }));
      if (!state.heading) fail(`${mode}: the page has no heading`);
      if (state.error) fail(`${mode}: the page says: ${state.error.split("\n")[0]}`);
      if (/^Page not found$/i.test(state.heading)) fail(`${mode}: page not found`);
    }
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
    links = await linksOf(page);
    if (opts.buttons) await checkButtons(page, path, way, mode);
    if (shots) await page.screenshot({ path: `${shots}/${way.name}${path.replace(/\W+/g, "_") || "_"}.png`, fullPage: true });
  } catch (e) {
    fail(String(e.message ?? e).split("\n")[0]);
  }
  page.removeAllListeners();
  for (const problem of new Set(problems)) failures.push(`${way} ${path}: ${problem}`);
  return links;
}

const credentials = () => ({ username: process.env.TWB_USER, password: process.env.TWB_PASSWORD });

async function signIn(context, username = credentials().username, password = credentials().password, path = "/api/v1/auth/login") {
  const reply = await context.request.post(path, { headers: { "X-TWB": "1" }, data: { username, password } });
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

let office = null;

/** One shared office of made-up data through the public API, then the rows of every area. */
async function seed() {
  const context = await browser.newContext({ baseURL: base });
  await signIn(context);
  const call = async (method, path, body) => {
    const reply = await context.request.fetch(path, { method, headers: { "X-TWB": "1" }, data: body });
    const text = await reply.text();
    let data = null;
    try {
      data = text ? JSON.parse(text) : null;
    } catch {
      data = text;
    }
    return { status: () => reply.status(), ok: () => reply.ok(), json: async () => data };
  };
  office = await makeOffice(call);
  const areas = only.length ? only : readdirSync("src/areas").sort();
  for (const area of areas) {
    if (!existsSync(`src/areas/${area}/walk.ts`)) continue;
    office.area = area;
    try {
      await (await import(`../src/areas/${area}/walk.ts`)).seed(office);
    } catch (e) {
      office.fail(String(e?.message ?? e).split("\n")[0]);
    }
  }
  office.area = "";
  for (const failure of office.failures) failures.push(failure);
  const made = Object.values(office.ids).filter((id) => id !== null).length;
  console.log(`Shared office made: ${made} rows, ${office.failures.length} seeding failures.`);
  await context.close();
}

const EXPECTED = {
  // The office is not signed in to the client portal: its pages send the person to the portal sign-in.
  clientPortalSignedOut: (mode, status, url) => mode !== "client" && status === 401 && url.startsWith("/api/v1/client-portal/"),
};

async function contextFor(way, mode) {
  const context = await browser.newContext({ viewport: way.viewport, reducedMotion: "reduce", baseURL: base });
  await context.addInitScript((theme) => {
    localStorage.setItem("twb.pseudo", "1");
    localStorage.setItem("twb.theme", theme);
  }, way.theme);
  if (mode === "admin") await signIn(context);
  else if (mode === "member") await signIn(context, MEMBER.username, MEMBER.password);
  else if (mode === "client") await signIn(context, PORTAL.username, PORTAL.password, "/api/v1/client-portal/login");
  return context;
}

/** Walks a list of paths in one way for one person. */
async function walkPaths(paths, way, mode, expected, buttons) {
  const context = await contextFor(way, mode);
  const checker = linkChecker(context);
  const left = [...paths];
  const seen = new Map();
  await Promise.all(
    Array.from({ length: SIDE }, async () => {
      const page = await context.newPage();
      const data = new Set();
      for (let path = left.shift(); path !== undefined; path = left.shift()) {
        const links = await visit(page, path, way, data, { mode, expected, buttons });
        for (const link of links) {
          if (!seen.has(link)) {
            const found = await checker.check(link);
            seen.set(link, found);
            if (!found) failures.push(`${mode} ${path}: link ${link} leads to no page`);
          }
        }
      }
      await page.close();
    }),
  );
  await checker.close();
  await context.close();
}

try {
  if (!server) {
    await firstStart();
    await seed();
  }
  let paths = [];
  for (const way of WAYS) {
    const context = await contextFor(way, "admin");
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
    const checker = linkChecker(context);
    const seen = new Map();
    await Promise.all(
      Array.from({ length: SIDE }, async () => {
        const page = await context.newPage();
        const data = new Set();
        for (let path = left.shift(); path !== undefined; path = left.shift()) {
          const buttons = way.name === "light" && path !== "/setup";
          const links = await visit(page, path, way, data, {
            mode: "admin",
            expected: (status, url) => EXPECTED.clientPortalSignedOut("admin", status, url),
            buttons,
          });
          for (const link of links) {
            if (!seen.has(link)) {
              const found = await checker.check(link);
              seen.set(link, found);
              if (!found) failures.push(`admin ${path}: link ${link} leads to no page`);
            }
          }
        }
        await page.close();
      }),
    );
    await checker.close();
    if (server) {
      const page = await context.newPage();
      const data = new Set();
      await context.request.post("/api/v1/mock", { headers: { "X-TWB": "1" }, data: { setup_needed: true } });
      await visit(page, "/setup", way, data);
      await context.request.post("/api/v1/mock", { headers: { "X-TWB": "1" }, data: { setup_needed: false } });
      await page.close();
    }
    await context.close();
  }
  if (!server) {
    // The member with few rights: every office page, in the light and on the phone.
    const officePaths = paths.filter((path) => !path.startsWith("/client-portal"));
    for (const way of WAYS.filter((w) => w.name !== "dark")) {
      await walkPaths(officePaths, way, "member", (status, url) => EXPECTED.clientPortalSignedOut("member", status, url), false);
    }
    // The client: the client pages with a signed-in client.
    const clientPaths = paths.filter((path) => path.startsWith("/client-portal"));
    for (const way of WAYS.filter((w) => w.name !== "dark")) {
      await walkPaths(clientPaths, way, "client", () => false, way.name === "light");
    }
  }
  console.log(`Walked ${paths.length + (server ? 1 : 0)} pages in ${WAYS.length} ways${server ? "" : ", then as member and as client"}.`);
  if (skippedButtons.length) {
    console.log(`Buttons not clicked (delete or send), ${skippedButtons.length}:`);
    for (const line of [...new Set(skippedButtons)].sort()) console.log(`  ${line}`);
  }
} finally {
  await browser.close();
  server?.close();
}
if (failures.length) {
  console.error(`${failures.length} failures:\n${failures.join("\n")}`);
  process.exit(1);
}
console.log("No failures.");
