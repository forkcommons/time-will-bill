// A small pretend program. An area adds its doors in src/areas/<area>/mock.ts: export function mock(): MockRoute[].
export interface MockInput {
  params: Record<string, string>;
  query: URLSearchParams;
  body: unknown;
  headers: Headers;
}
export interface MockReply {
  status: number;
  body: unknown;
}
export type MockRoute = [method: "GET" | "POST" | "PUT" | "PATCH" | "DELETE", path: string, answer: (input: MockInput) => MockReply];

export const ok = (body: unknown, status = 200): MockReply => ({ status, body });
export const problem = (status: number, error: string, extra: Record<string, unknown> = {}): MockReply => ({ status, body: { error, code: "", fields: {}, ...extra } });

/** {items,total,page,per_page} with sort "name" or "-name". */
export function paged<T>(all: T[], query: URLSearchParams) {
  const page = Number(query.get("page")) || 1;
  const per_page = Math.min(Number(query.get("per_page")) || 25, 100);
  const sort = query.get("sort") ?? "";
  const key = sort.replace(/^-/, "") as keyof T;
  const rows = sort ? [...all].sort((a, b) => (a[key] < b[key] ? -1 : a[key] > b[key] ? 1 : 0) * (sort.startsWith("-") ? -1 : 1)) : all;
  return { items: rows.slice((page - 1) * per_page, page * per_page), total: all.length, page, per_page };
}

function match(pattern: string, path: string): Record<string, string> | null {
  const want = pattern.split("/");
  const got = path.split("/");
  if (want.length !== got.length) return null;
  const params: Record<string, string> = {};
  for (const [i, part] of want.entries()) {
    if (part.startsWith(":")) params[part.slice(1)] = decodeURIComponent(got[i]!);
    else if (part !== got[i]) return null;
  }
  return params;
}

export async function handle(routes: MockRoute[], request: Request): Promise<MockReply> {
  const url = new URL(request.url);
  if (request.method !== "GET" && !request.headers.get("X-TWB")) return problem(403, "The X-TWB header is missing.");
  const type = request.headers.get("content-type") ?? "";
  const body: unknown = type.includes("json") ? await request.json() : null;
  // A fixed path wins over one with a parameter.
  const sorted = [...routes].sort((a, b) => a[1].split(":").length - b[1].split(":").length);
  for (const [method, pattern, answer] of sorted) {
    const params = method === request.method && match(pattern, url.pathname);
    if (params) return answer({ params, query: url.searchParams, body, headers: request.headers });
  }
  return problem(404, "Not found");
}

/** For tests: vi.stubGlobal("fetch", mockFetch(routes)). */
export function mockFetch(routes: MockRoute[]) {
  return async (path: string | URL, init?: RequestInit) => {
    const reply = await handle(routes, new Request(new URL(path, "http://mock.invalid"), init));
    return new Response(JSON.stringify(reply.body), { status: reply.status, headers: { "content-type": "application/json" } });
  };
}
