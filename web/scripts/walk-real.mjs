// npm run walk:real: builds the screens and the real program, starts it on an empty throw-away
// folder and a free port of 127.0.0.1, does the first start through the screens, walks every
// page, stops the program by its own process number and removes the folder.
// Extra arguments go to walk.mjs: `npm run walk:real -- <area> <area>`.
import { spawn, spawnSync } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const web = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const root = resolve(web, "..");
const npm = process.platform === "win32" ? "npm.cmd" : "npm";
const cargo = process.platform === "win32" ? "cargo.exe" : "cargo";

function run(command, args, cwd, env = process.env) {
  const done = spawnSync(command, args, { cwd, stdio: "inherit", env, shell: process.platform === "win32" });
  if (done.status !== 0) {
    console.error(`${command} ${args.join(" ")} failed with ${done.status ?? done.signal}`);
    process.exit(done.status ?? 1);
  }
}

function freePort() {
  return new Promise((done, fail) => {
    const probe = createServer();
    probe.once("error", fail);
    probe.listen(0, "127.0.0.1", () => {
      const port = probe.address().port;
      probe.close(() => done(port));
    });
  });
}

async function waitFor(url, tries = 60) {
  for (let i = 0; i < tries; i += 1) {
    try {
      const reply = await fetch(url, { signal: AbortSignal.timeout(1000) });
      if (reply.ok) return true;
    } catch {
      // not up yet
    }
    await new Promise((done) => setTimeout(done, 500));
  }
  return false;
}

console.log("Building the screens…");
run(npm, ["run", "build"], web);
console.log("Building the program…");
run(cargo, ["build", "-q", "-p", "twb-server", "-j", "6"], root);

const exe = join(root, "target", "debug", process.platform === "win32" ? "twb.exe" : "twb");
if (!existsSync(exe)) {
  console.error(`The program was not built: ${exe} is missing.`);
  process.exit(1);
}

const data = mkdtempSync(join(tmpdir(), "twb-walk-real-"));
const port = await freePort();
const base = `http://127.0.0.1:${port}`;
const log = join(data, "server.log");
const user = process.env.TWB_USER ?? "owner";
const password = process.env.TWB_PASSWORD ?? "walk-test-pass-1";

console.log(`Starting ${exe} on ${base} with ${data}`);
// TWB_NO_OUTSIDE: the walked program refuses every call to another program (HTTP, mail, AS4,
// LDAP) before a name is looked up or a connection is made, so the walk cannot reach the internet.
const server = spawn(exe, ["--no-browser", "--data", data, "--listen", "127.0.0.1", "--port", String(port)], {
  cwd: root,
  stdio: ["ignore", "pipe", "pipe"],
  env: { ...process.env, TWB_NO_OUTSIDE: "1" },
});
// The program's log is kept in target/walk-real-server.log, also when the walk breaks off.
const serverFile = join(root, "target", "walk-real-server.log");
writeFileSync(serverFile, "");
let serverLog = "";
const keep = (chunk) => {
  serverLog += chunk.toString();
  appendFileSync(serverFile, chunk);
};
server.stdout.on("data", keep);
server.stderr.on("data", keep);

let exited = false;
const stop = () =>
  new Promise((done) => {
    if (exited || server.exitCode !== null) return done();
    server.once("exit", () => {
      exited = true;
      done();
    });
    server.kill();
    setTimeout(() => {
      if (!exited) {
        try {
          process.kill(server.pid);
        } catch {
          // already gone
        }
      }
      done();
    }, 5000);
  });

let code = 1;
try {
  if (!(await waitFor(`${base}/`))) throw new Error(`The program did not start at ${base}.\n${serverLog}`);
  const linkRun = spawnSync(exe, ["setup-link", "--data", data, "--base", base], { cwd: root, encoding: "utf8" });
  const link = /https?:\/\/\S+/.exec(`${linkRun.stdout ?? ""}\n${linkRun.stderr ?? ""}`)?.[0];
  if (!link) throw new Error(`setup-link printed no link.\n${linkRun.stdout}\n${linkRun.stderr}`);
  console.log("Walking the real program…");
  const walk = spawnSync(process.execPath, ["scripts/walk.mjs", ...process.argv.slice(2)], {
    cwd: web,
    stdio: "inherit",
    env: { ...process.env, TWB_URL: base, TWB_USER: user, TWB_PASSWORD: password, TWB_SETUP_LINK: link },
  });
  code = walk.status ?? 1;
  if (code !== 0) {
    console.error("---- program log (last 40 lines) ----");
    console.error(serverLog.split("\n").slice(-40).join("\n"));
  }
} catch (e) {
  console.error(String(e.message ?? e));
  code = 1;
} finally {
  await stop();
  try {
    rmSync(data, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  } catch (e) {
    console.error(`Could not remove ${data}: ${e.message}`);
    code = code || 1;
  }
}
process.exit(code);
