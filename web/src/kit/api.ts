// The only door to the program. Areas use api.get/post/..., never fetch.
import { t } from "./t.ts";

export interface Page<T> {
  items: T[];
  total: number;
  page: number;
  per_page: number;
}

export class ApiError extends Error {
  status: number;
  code: string;
  fields: Record<string, string>;
  /** The whole reply, for extra keys of a door. */
  data: unknown;
  /** True when the refused request only read (GET): the screen has nothing to show then. */
  read = false;
  constructor(status: number, message: string, code = "", fields: Record<string, string> = {}, data: unknown = null) {
    super(message);
    this.status = status;
    this.code = code;
    this.fields = fields;
    this.data = data;
  }
}

export type Params = Record<string, string | number | boolean | null | undefined>;

export function withParams(path: string, params?: Params): string {
  const query = new URLSearchParams();
  for (const [key, value] of Object.entries(params ?? {})) {
    if (value !== undefined && value !== null && value !== "") query.set(key, String(value));
  }
  const text = query.toString();
  return text ? `${path}${path.includes("?") ? "&" : "?"}${text}` : path;
}

let onSignedOut: () => void = () => {
  const next = location.pathname + location.search;
  location.assign(next.startsWith("/sign-in") ? "/sign-in" : withParams("/sign-in", { next }));
};
export const setSignedOutHandler = (handler: () => void) => {
  onSignedOut = handler;
};

/** A clear text for a status, used when the program sends none. */
function statusText(status: number): string {
  if (status === 403) return t("You may not do this. Ask your office administrator.");
  if (status === 404) return t("This was not found. It may have been deleted, or you may not see it.");
  if (status === 409) return t("Somebody changed this in the meantime. Reload the page and try again.");
  if (status === 422) return t("Some entries are not right. Please check them.");
  if (status === 0) return t("The program could not be reached. Check your connection and try again.");
  return t("Something went wrong. Please try again.");
}

async function send<T>(method: string, path: string, body?: unknown, redirect401 = true): Promise<T> {
  const headers: Record<string, string> = { "X-TWB": "1", Accept: "application/json" };
  let payload: BodyInit | undefined;
  if (body instanceof FormData) payload = body;
  else if (body !== undefined) {
    headers["Content-Type"] = "application/json";
    payload = JSON.stringify(body);
  }
  let response: Response;
  try {
    response = await fetch(path, { method, headers, body: payload, credentials: "same-origin" });
  } catch {
    throw new ApiError(0, statusText(0));
  }
  const type = response.headers.get("content-type") ?? "";
  const data: unknown = type.includes("json") ? await response.json().catch(() => null) : null;
  if (response.ok) return data as T;
  if (response.status === 401 && redirect401) onSignedOut();
  const problem = (data ?? {}) as { error?: string; code?: string; fields?: Record<string, string> };
  const refusal = new ApiError(response.status, problem.error || statusText(response.status), problem.code, problem.fields ?? {}, data);
  refusal.read = method === "GET";
  throw refusal;
}

export const api = {
  get: <T>(path: string, params?: Params) => send<T>("GET", withParams(path, params)),
  post: <T = unknown>(path: string, body?: unknown) => send<T>("POST", path, body),
  put: <T = unknown>(path: string, body?: unknown) => send<T>("PUT", path, body),
  patch: <T = unknown>(path: string, body?: unknown) => send<T>("PATCH", path, body),
  del: <T = unknown>(path: string, body?: unknown) => send<T>("DELETE", path, body),
  /** For the sign-in page only: a 401 there means a wrong password, not an ended session. */
  postOpen: <T = unknown>(path: string, body?: unknown) => send<T>("POST", path, body, false),
};

/** FormData for forms with files; other values are sent as JSON text in "data". */
export function toFormData(values: Record<string, unknown>): FormData {
  const form = new FormData();
  const plain: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(values)) {
    if (value instanceof File) form.append(key, value);
    else if (Array.isArray(value) && value[0] instanceof File) value.forEach((file: File) => form.append(key, file));
    else plain[key] = value;
  }
  form.append("data", JSON.stringify(plain));
  return form;
}
