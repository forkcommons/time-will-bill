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
/** Each failure is also printed at once, so a walk that breaks off still says what it found. */
const report = failures.push.bind(failures);
failures.push = (line) => {
  console.log(`FAIL ${line}`);
  return report(line);
};
const skippedButtons = [];
const closedPages = [];
const quietButtons = [];
let watched = false;
let lastClick = "";
// The menu and top bar are the same on every page: each of their buttons is clicked once per person.
const clickedFrame = new Set();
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

/** The pseudo language wraps every text of the screens in marks; compare without them. */
const plain = (text) => (text ?? "").replace(/[⟦⟧]/g, "").trim();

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
      const h1 = plain(await page.locator("h1").first().innerText());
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

// Buttons that delete, send, save or end the session are listed, not clicked.
const SKIP_BUTTON =
  /\b(delete|remove|erase|clear|purge|send|resend|email|submit|save|test|sync|connect|check for|approve|reject|accept|decline|void|archive|deactivate|revoke|reset|restore|pay|reissue|write off|sign out|log out|see as|stop seeing|activate|inactive|hold|fetch|complete|reopen|lock|receive|received)\b|\bclose \w|^close$|\bcancel\b \S/i;

/** Reads what a click could change: the address, the document and the look. */
const snapshot = (page) =>
  page.evaluate(() => ({
    href: location.href,
    dom: document.documentElement.getAttribute("data-theme") + document.body.innerHTML,
    form: [...document.querySelectorAll("input, select, textarea")].map((el) => `${el.value}|${el.checked}`).join(","),
    dialogs: [...document.querySelectorAll("[role=dialog], dialog[open], .overlay")].filter((el) => el.checkVisibility()).length,
    printed: window.twbPrinted ?? 0,
  }));

/** Clicks the safe buttons of the page: each must do something; the others are listed. */
async function checkButtons(page, path, way) {
  const done = new Set();
  const retried = new Set();
  let rounds = 0;
  // The chat popup is remembered as open across loads; left so, it lies over the whole page.
  const fresh = async () => {
    await page.evaluate(() => localStorage.removeItem("twb.chat.widget")).catch(() => {});
    await page.goto(base + path);
    await settle(page);
  };
  // A page that is an error document of the browser has no storage to ask.
  if (await page.evaluate(() => !!localStorage.getItem("twb.chat.widget")).catch(() => false)) await fresh();
  while (rounds < 250) {
    const buttons = await page.evaluate(() => {
      const seen = new Map();
      return [...document.querySelectorAll("button")].map((b, i) => {
        const text = (b.innerText || "").replace(/[⟦⟧]/g, "").trim().replace(/\s+/g, " ");
        const name = (b.getAttribute("aria-label") || b.getAttribute("title") || "").replace(/[⟦⟧]/g, "").trim();
        const kind = text.includes(" : ") ? text.split(" : ").pop() : text;
        const nth = seen.get(`${kind}|${name}`) ?? 0;
        seen.set(`${kind}|${name}`, nth + 1);
        const ids = (b.getAttribute("aria-describedby") || "").split(/\s+/).filter(Boolean);
        return {
          i,
          // The name stays when a button's text changes ("Press keys…").
          // "Title : Overlaps another element" is one kind of button, whatever its element is called.
          key: `${name || (text.includes(" : ") ? text.split(" : ").pop() : text)}|${nth}`,
          nth,
          text,
          name,
          frame: !!b.closest(".rail, .topbar, .bottom-bar"),
          disabled: b.disabled || b.getAttribute("aria-disabled") === "true",
          reason: (b.getAttribute("title") || ids.map((id) => document.getElementById(id)?.textContent ?? "").join(" ")).trim(),
          chosen: ["aria-pressed", "aria-selected"].some((a) => b.getAttribute(a) === "true") || b.hasAttribute("aria-current"),
          visible: !!b.checkVisibility(),
        };
      });
    });
    const next = buttons.find((b) => b.visible && !done.has(b.key));
    if (!next) break;
    done.add(next.key);
    // The same button in row after row is one control: five of them say enough.
    if (next.nth >= 5) continue;
    if (next.frame) {
      const shared = next.key.replace(/\d+/g, "#");
      if (clickedFrame.has(shared)) continue;
      clickedFrame.add(shared);
    }
    const label = next.text || next.name || `button ${next.i}`;
    if (next.disabled) {
      // A pager arrow at its end is its own reason.
      // A button that says it is working ("Creating...") is its own reason.
      if (!next.reason && !/(\.\.\.|…)$/.test(label) && !/^(previous|next|‹|›|←|→|↑|↓|<|>)/i.test(label)) failures.push(`${way} ${path}: button "${label}" is switched off without a reason`);
      continue;
    }
    // A module preset (it has a description as its title) switches parts off for the whole office.
    if (label === "⠿" || path.endsWith("/pay") || (path === "/settings/modules" && next.reason) || SKIP_BUTTON.test(label) || (next.name && SKIP_BUTTON.test(next.name))) {
      skippedButtons.push(`${path}: ${label}`);
      continue;
    }
    if (process.env.TWB_WATCH && office?.ids.project) {
      const state = await page.request.get(`${base}/api/v1/projects/${office.ids.project}`).then((r) => r.json(), () => null);
      const now = state?.project?.status ?? state?.status;
      if (now && now !== "active" && !watched) console.log(`WATCH the project is ${now} before ${path}: ${label}; last click was ${lastClick}`);
      watched ||= !!now && now !== "active";
    }
    lastClick = `${path}: ${label}`;
    if (process.env.TWB_TRACE) console.log(`CLICK ${new Date().toISOString()} ${path}: ${label}`);
    rounds += 1;
    const before = await snapshot(page);
    let effect = false;
    const mark = () => (effect = true);
    const events = ["request", "download", "popup", "filechooser"];
    for (const event of events) page.on(event, mark);
    const native = (dialog) => {
      effect = true;
      void dialog.dismiss().catch(() => {});
    };
    page.on("dialog", native);
    try {
      await page.locator("button").nth(next.i).click({ timeout: 2500 });
      await page.waitForTimeout(250);
      const after = await snapshot(page);
      const changed = effect || after.href !== before.href || after.dom !== before.dom || after.form !== before.form || after.printed !== before.printed;
      if (!changed && !next.chosen) {
        if (/^(apply|filter|show|update)\b|^show recent|^enable all|^suggest|^refresh warnings/i.test(label)) quietButtons.push(`${path}: ${label}`);
        else failures.push(`${way} ${path}: button "${label}" opens nothing`);
      }
      if (after.href !== before.href) {
        await fresh();
      } else if (after.dialogs > before.dialogs) {
        await page.keyboard.press("Escape");
        await page.waitForTimeout(80);
        if ((await snapshot(page)).dialogs > before.dialogs) {
          await fresh();
        }
      }
    } catch (e) {
      // One more try on a fresh page, where the button is looked up anew: something an earlier
      // click left open may lie over it, or the list may have been drawn again.
      if (!retried.has(next.key)) {
        retried.add(next.key);
        done.delete(next.key);
        clickedFrame.delete(next.key.replace(/\d+/g, "#"));
        await fresh();
        continue;
      }
      const over = await page.evaluate(() => document.querySelector("dialog[open]")?.textContent?.slice(0, 80) ?? "").catch(() => "");
      failures.push(`${way} ${path}: ${over ? `[open dialog: ${over}] ` : ""}button "${label}" could not be clicked (${String(e.message).split("\n")[0]} ${/.*(intercepts pointer events|not visible|not stable|not enabled|outside of the viewport).*/.exec(String(e.message))?.[0] ?? ""})`);
      await fresh();
    } finally {
      for (const event of events) page.off(event, mark);
      page.off("dialog", native);
    }
  }
  if (rounds === 250) failures.push(`${way} ${path}: more than 250 buttons; the rest were not clicked`);
}

async function visit(page, path, way, data, opts = {}) {
  const problems = [];
  const fail = (text) => problems.push(text);
  const mode = opts.mode ?? "admin";
  const expected = opts.expected ?? (() => false);
  // A refused or failed request is judged by onResponse below; the browser's line about it says no more.
  const onConsole = (m) => m.type() === "error" && !/^Failed to load resource:/.test(m.text()) && fail(`console: ${m.text()}`);
  // The member may meet 403 only on a page that then says in a friendly way that it is not allowed.
  const refused = [];
  const onError = (e) => fail(`page error: ${e.message}`);
  // Leaving a page cuts what is still open (live updates); that is not a failure.
  const onFailed = (r) => !/ERR_ABORTED/.test(r.failure()?.errorText ?? "") && fail(`request failed: ${r.url()}`);
  const onResponse = async (r) => {
    if (r.status() >= 400) {
      if (r.url().includes("/api/")) strings(await r.json().catch(() => null), data);
      if (mode === "member" && (r.status() === 403 || r.status() === 404)) return refused.push(`${r.status()} ${new URL(r.url()).pathname}`);
      const { pathname } = new URL(r.url());
      const why = await r.json().then((b) => b?.error ?? "", () => "");
      if (!expected(r.status(), pathname) && !REFUSED.some(([status, path, text]) => status === r.status() && path.test(pathname) && (!text || text.test(why)))) {
        return fail(`reply ${r.status()}: ${pathname}${why ? ` (${why})` : ""}`);
      }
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
        closed: [...document.querySelectorAll("h1")].map((h) => h.textContent.replace(/[⟦⟧]/g, "").trim()).find((h) => h === "No permission" || h === "Not found"),
      }));
      state.heading = plain(state.heading);
      if (state.closed) closedPages.push(`${path}: ${state.closed}`);
      else if (mode === "member") for (const url of refused.filter((url) => !PROBES.test(url))) fail(`member: refused but the page does not say so: ${url}`);
      if (!state.heading) fail(`${mode}: the page has no heading`);
      if (state.error) fail(`${mode}: the page says: ${state.error.split("\n")[0]}`);
      if (/^Page not found$/i.test(state.heading) && path !== "/not-a-page" && path !== "/client-portal/error") fail(`${mode}: page not found`);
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
    if (opts.buttons) await checkButtons(page, path, way.name);
    if (shots) await page.screenshot({ path: `${shots}/${way.name}${path.replace(/\W+/g, "_") || "_"}.png`, fullPage: true });
  } catch (e) {
    fail(String(e.message ?? e).split("\n")[0]);
  }
  page.removeAllListeners();
  for (const problem of new Set(problems)) failures.push(`${way.name} ${mode} ${path}: ${problem}`);
  return links;
}

const credentials = () => ({ username: process.env.TWB_USER, password: process.env.TWB_PASSWORD });

async function signIn(context, username = credentials().username, password = credentials().password, path = "/api/v1/auth/login") {
  const reply = await context.request.post(path, { headers: { "X-TWB": "1" }, data: { username, password }, timeout: 120000 });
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
    // Before the setup the program answers only the setup doors; the page then falls back to English.
    await visit(await looking.newPage(), "/setup", way, new Set(), { expected: (status, url) => status === 401 && url === "/api/v1/info" });
    await looking.close();
  }
  const press = (name) => page.getByRole("button", { name, exact: true }).click();
  const password = page.locator('input[autocomplete="new-password"]');
  await page.goto("/");
  await page.waitForURL("**/setup");
  if (!process.env.TWB_SETUP_LINK) throw new Error("A new program: give TWB_SETUP_LINK, the line that `twb setup-link` prints.");
  // From here on: before this, the 401 that leads to the setup is meant to be.
  page.on("pageerror", (e) => failures.push(`first start: page error: ${e.message}`));
  page.on("console", (m) => m.type() === "error" && !/^Failed to load resource:/.test(m.text()) && failures.push(`first start: console: ${m.text()}`));
  page.on("response", (r) => r.status() >= 400 && new URL(r.url()).pathname !== "/api/v1/info" && failures.push(`first start: reply ${r.status()}: ${new URL(r.url()).pathname}`));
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
  office = await makeOffice(call, base);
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

// Refusals that a click on the walk's made-up office must get, each with its cause; the screen says why.
const REFUSED = [
  // Empty forms and second tries of the walk's own clicks.
  [409, /^\/api\/v1\/weekly-goals$/, /already exists/],
  [409, /^\/api\/v1\/focus-sessions\/start$/, /already exists/],
  [400, /^\/api\/v1\/timer\/(pause|stop|adjust|resume)$/, /No active timer/],
  [409, /^\/api\/v1\/timer\/(start|resume\/\d+)$/, /already have an active timer/],
  [400, /^\/api\/v1\/workday\/(end|break\/(start|end))$/, /No active workday|No active break|Start work before/],
  [409, /^\/api\/chat\/channels\/\d+\/leave$/, /only admin/],
  [400, /^\/api\/v1\/roles$/, /name is required/],
  [400, /^\/api\/v1\/timer\/start$/, /project or client must be selected/],
  [400, /^\/api\/v1\/timesheet\/copy$/, /no entries|overlaps with an existing entry/],
  [404, /^\/api\/v1\/client-portal\/survey\/demo-token$/], // no door gives a survey link
  [503, /^\/api\/ai\/context-preview$/], // no AI service is set up
  [502, /^\/api\/v1\/calendar-integrations\/\d+\/certificate$/], // the CalDAV server is made up
  [400, /^\/api\/v1\/calendar-integrations\/ics-file$/], // no file was chosen
  [400, /^\/api\/v1\/peppol\/setup-wizard\/check-bridge$/], // no Peppol bridge is set up
  [400, /^\/api\/integrations\/activitywatch\/buckets$/], // no ActivityWatch runs here
];

// Two screens ask a door for approvers to learn what they may show; a member is told no and the
// screen leaves that part out.
const PROBES = /^403 \/api\/v1\/(timesheet-policy|reports\/compliance\/locked-periods)$/;

const EXPECTED = {
  // The office is not signed in to the client portal: its pages send the person to the portal sign-in.
  clientPortalSignedOut: (mode, status, url) => mode !== "client" && (status === 401 || status === 403) && url.startsWith("/api/v1/client-portal/"),
};

async function contextFor(way, mode) {
  const context = await browser.newContext({ viewport: way.viewport, reducedMotion: "reduce", baseURL: base, permissions: ["clipboard-read", "clipboard-write"] });
  await context.addInitScript((theme) => {
    window.print = () => (window.twbPrinted = (window.twbPrinted ?? 0) + 1);
    if (location.protocol === "about:") return;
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
  let context;
  try {
    context = await contextFor(way, mode);
  } catch (e) {
    failures.push(`${way.name} ${mode}: not walked: ${e.message}`);
    return;
  }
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
    let context;
    try {
      context = await contextFor(way, "admin");
    } catch (e) {
      failures.push(`${way.name} admin: not walked: ${String(e.message).split("\n")[0]}`);
      continue;
    }
    console.log(`PASS ${way.name} admin ${new Date().toISOString()}`);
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
      // In the real program the sample address of a route is exchanged for that of a row the walk made.
      if (!server) {
        paths = paths.map((path) => {
          if (!/\/(\d+|demo-token)(\/|$)/.test(path)) return path;
          const real = office.samples.get(path);
          if (!real) failures.push(`seed: no row was made for the page ${path}`);
          return real ?? path;
        });
      }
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
          // Buttons and links are proved against the real program; the pretend one has only some doors.
          const buttons = !server && way.name === "light" && path !== "/setup";
          const links = await visit(page, path, way, data, {
            mode: "admin",
            expected: (status, url) => EXPECTED.clientPortalSignedOut("admin", status, url),
            buttons,
          });
          for (const link of server ? [] : links) {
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
  if (closedPages.length) console.log(`Pages that tell the member or client they may not see them, ${new Set(closedPages).size}:\n  ${[...new Set(closedPages)].sort().join("\n  ")}`);
  if (quietButtons.length) console.log(`Buttons that read the same list again, nothing to see (filter unchanged), ${new Set(quietButtons).size}:\n  ${[...new Set(quietButtons)].sort().join("\n  ")}`);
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
