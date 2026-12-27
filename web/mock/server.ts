// The pretend program over HTTP: the middleware of `npm run dev`, and a server for the walk.
import { createReadStream, existsSync, readdirSync, statSync } from "node:fs";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { extname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import type { Plugin } from "vite";
import { core } from "./core.ts";
import { handle, type MockRoute } from "./handle.ts";

const web = fileURLToPath(new URL("..", import.meta.url));
const TYPES: Record<string, string> = { ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml", ".woff2": "font/woff2", ".json": "application/json" };

export async function allRoutes(): Promise<MockRoute[]> {
  const areas = join(web, "src", "areas");
  const files = readdirSync(areas).map((name) => join(areas, name, "mock.ts")).filter((file) => existsSync(file));
  const loaded = await Promise.all(files.map((file) => import(pathToFileURL(file).href) as Promise<{ mock: () => MockRoute[] }>));
  return [...core(), ...loaded.flatMap((m) => m.mock())];
}

async function api(routes: MockRoute[], req: IncomingMessage, res: ServerResponse) {
  if (req.url?.startsWith("/api/v1/live") || req.url?.startsWith("/api/v1/client-portal/live")) {
    res.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" });
    res.write(": alive\n\n");
    return;
  }
  const chunks: Buffer[] = [];
  for await (const chunk of req) chunks.push(chunk as Buffer);
  const headers = new Headers();
  for (const [name, value] of Object.entries(req.headers)) if (typeof value === "string" && !name.startsWith(":")) headers.set(name, value);
  const body = chunks.length ? Buffer.concat(chunks) : undefined;
  const reply = await handle(routes, new Request(new URL(req.url ?? "/", "http://mock.invalid"), { method: req.method, headers, body }));
  res.writeHead(reply.status, { "content-type": "application/json" });
  res.end(JSON.stringify(reply.body));
}

export function mockMiddleware(): Plugin {
  return {
    name: "twb-mock",
    async configureServer(server) {
      const routes = await allRoutes();
      server.middlewares.use((req, res, next) => (req.url?.startsWith("/api/") ? void api(routes, req, res).catch(next) : next()));
    },
  };
}

/** The built screens plus the pretend program on a free port of 127.0.0.1. */
export async function startMockServer(dist: string) {
  const routes = await allRoutes();
  const root = resolve(dist);
  const server = createServer((req, res) => {
    if (req.url?.startsWith("/api/")) {
      void api(routes, req, res).catch((e: unknown) => {
        console.error(e);
        res.writeHead(500).end();
      });
      return;
    }
    let file = join(root, new URL(req.url ?? "/", "http://mock.invalid").pathname);
    if (!file.startsWith(root) || !existsSync(file) || !statSync(file).isFile()) file = join(root, "index.html");
    res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
    createReadStream(file).pipe(res);
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  const address = server.address() as { port: number };
  return {
    url: `http://127.0.0.1:${address.port}`,
    close: () => {
      server.closeAllConnections();
      server.close();
    },
  };
}
