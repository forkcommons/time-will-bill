/**
 * Typed client for the Time Will Bill `/api/v1/*` API.
 * Uses Bearer `tt_...` API tokens (no cookies persisted in the extension).
 */

export interface TimerRecord {
  id: number;
  project_id?: number | null;
  project_name?: string | null;
  project?: string | null;
  client_id?: number | null;
  client_name?: string | null;
  client?: string | null;
  task_id?: number | null;
  task_name?: string | null;
  task?: string | null;
  start_time: string;
  paused?: boolean;
  paused_at?: string | null;
  break_seconds?: number;
  current_duration?: number;
  duration_formatted?: string;
  idle_notified?: boolean;
  idle_notified_at?: string | null;
  needs_review?: boolean;
  idle_flagged_at?: string | null;
  last_heartbeat_at?: string | null;
  notes?: string | null;
  tags?: string[] | null;
}

export interface TimerStatusResponse {
  active: boolean;
  timer: TimerRecord | null;
  idle_timeout_minutes?: number;
  idle_unanswered_action?: string;
  idle_notified?: boolean;
  needs_review?: boolean;
}

export interface ClientItem {
  id: number;
  name: string;
  email?: string | null;
}

export interface ProjectItem {
  id: number;
  name: string;
  code?: string | null;
  client_id?: number | null;
  favorite?: boolean;
  status?: string;
  last_used_at?: string | null;
}

export interface TaskItem {
  id: number;
  name: string;
  project_id?: number | null;
  status?: string;
}

export interface UserInfo {
  id?: number;
  username?: string;
  email?: string;
  full_name?: string;
}

export interface ApiErrorInfo {
  ok: false;
  code: string;
  message: string;
  status?: number;
  data?: Record<string, unknown> | null;
}

export class TwbApiError extends Error {
  readonly code: string;
  readonly status?: number;
  readonly data?: Record<string, unknown> | null;

  constructor(info: ApiErrorInfo) {
    super(info.message);
    this.name = 'TwbApiError';
    this.code = info.code;
    this.status = info.status;
    this.data = info.data;
  }
}

export interface ServerInfoResult {
  ok: boolean;
  code?: string;
  message?: string;
  app_version?: string | null;
  timezone?: string | null;
}

export interface LoginResult {
  ok: boolean;
  token?: string;
  code?: string;
  message?: string;
  status?: number;
  requires_2fa?: boolean;
  temp_token?: string;
}

export interface SessionResult {
  ok: boolean;
  user?: UserInfo;
  code?: string;
  message?: string;
  status?: number;
}

export interface PaginationInfo {
  page?: number;
  pages?: number;
  total?: number;
}

export function normalizeServerUrl(value: string | null | undefined): string {
  let url = String(value ?? '').trim();
  if (!url) return '';
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(url)) url = `https://${url}`;
  return url.replace(/\/+$/, '');
}

export function originFromServerUrl(serverUrl: string | null | undefined): string | null {
  const normalized = normalizeServerUrl(serverUrl);
  if (!normalized) return null;
  try {
    return `${new URL(normalized).origin}/*`;
  } catch {
    return null;
  }
}

export function buildAuthHeaders(token: string | null | undefined, extra: Record<string, string> = {}): Record<string, string> {
  const headers: Record<string, string> = {
    Accept: 'application/json',
    'x-twb': '1',
    ...extra,
  };
  if (token) headers.Authorization = `Bearer ${token}`;
  return headers;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  return value && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : null;
}

function strField(obj: Record<string, unknown> | null, key: string): string | undefined {
  const val = obj?.[key];
  return typeof val === 'string' && val.length > 0 ? val : undefined;
}

function isInfoPayload(data: unknown): data is Record<string, unknown> {
  const rec = asRecord(data);
  if (!rec) return false;
  return rec.api_version === 'v1' && typeof rec.endpoints === 'object' && rec.endpoints !== null;
}

export function classifyError(
  error: unknown,
  response?: { status: number },
  rawData?: unknown,
): ApiErrorInfo {
  const data = asRecord(rawData);
  if (response) {
    const status = response.status;
    if (status === 401) {
      return { ok: false, code: 'UNAUTHORIZED', message: 'Authentication failed. Sign in again.', status };
    }
    if (status === 403) {
      const requires2fa = Boolean(data?.requires_2fa || data?.second_step);
      return {
        ok: false,
        code: requires2fa ? 'REQUIRES_2FA' : 'FORBIDDEN',
        message: strField(data, 'error') ?? strField(data, 'message') ?? 'Access denied for this account.',
        status,
        data,
      };
    }
    if (status === 409) {
      return {
        ok: false,
        code: strField(data, 'error_code') ?? 'CONFLICT',
        message: strField(data, 'error') ?? strField(data, 'message') ?? 'Conflict',
        status,
        data,
      };
    }
    if (status === 400 || status === 422) {
      return {
        ok: false,
        code: strField(data, 'error_code') ?? 'VALIDATION',
        message: strField(data, 'error') ?? strField(data, 'message') ?? 'Request failed',
        status,
        data,
      };
    }
    if (status >= 500) {
      return { ok: false, code: 'SERVER_ERROR', message: 'Server error. Try again later.', status };
    }
    return {
      ok: false,
      code: `HTTP_${status}`,
      message: strField(data, 'error') ?? strField(data, 'message') ?? `Server returned HTTP ${status}`,
      status,
      data,
    };
  }
  if (error instanceof Error && error.name === 'AbortError') {
    return { ok: false, code: 'TIMEOUT', message: 'Request timed out. Check URL, VPN, or firewall.' };
  }
  return {
    ok: false,
    code: 'NETWORK',
    message: 'Server not reachable. Check the URL, VPN, firewall, and that Time Will Bill is running.',
  };
}

async function parseJsonSafe(response: Response): Promise<unknown> {
  const text = await response.text();
  if (!text) return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return null;
  }
}

export interface ApiClientOptions {
  timeoutMs?: number;
  fetchImpl?: typeof fetch;
}

export class ApiClient {
  readonly baseUrl: string;
  readonly token: string | null;
  private readonly timeoutMs: number;
  private readonly fetchImpl: typeof fetch;

  constructor(baseUrl: string, token: string | null = null, options: ApiClientOptions = {}) {
    this.baseUrl = normalizeServerUrl(baseUrl);
    this.token = token;
    this.timeoutMs = options.timeoutMs ?? 15_000;
    this.fetchImpl = options.fetchImpl ?? globalThis.fetch.bind(globalThis);
  }

  async request<T = Record<string, unknown>>(method: string, path: string, body?: unknown): Promise<T> {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), this.timeoutMs);
    const headers = buildAuthHeaders(this.token, body !== undefined ? { 'Content-Type': 'application/json' } : {});

    try {
      const response = await this.fetchImpl(`${this.baseUrl}${path}`, {
        method,
        headers,
        body: body !== undefined ? JSON.stringify(body) : undefined,
        signal: controller.signal,
      });
      const data = await parseJsonSafe(response);
      if (!response.ok) {
        throw new TwbApiError(classifyError(null, response, data));
      }
      return (data ?? {}) as T;
    } catch (error) {
      if (error instanceof TwbApiError) throw error;
      throw new TwbApiError(classifyError(error));
    } finally {
      clearTimeout(timer);
    }
  }

  static async testPublicServerInfo(baseUrl: string, options?: ApiClientOptions): Promise<ServerInfoResult> {
    const normalized = normalizeServerUrl(baseUrl);
    if (!normalized) return { ok: false, code: 'NO_URL', message: 'Please enter a server URL.' };
    try {
      const parsed = new URL(normalized);
      if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
        return { ok: false, code: 'BAD_URL', message: 'Server URL must start with http:// or https://.' };
      }
    } catch {
      return { ok: false, code: 'BAD_URL', message: 'Server URL is not valid.' };
    }

    const client = new ApiClient(normalized, null, options);
    try {
      const data = await client.request<unknown>('GET', '/api/v1/info');
      if (!isInfoPayload(data)) {
        return {
          ok: false,
          code: 'NOT_TWB',
          message: 'This address did not return a Time Will Bill API response. Use the base URL only.',
        };
      }
      if (data.setup_required === true) {
        return {
          ok: false,
          code: 'SETUP_REQUIRED',
          message: 'Time Will Bill is not set up yet. Finish setup in a browser first.',
        };
      }
      return {
        ok: true,
        app_version: strField(data, 'app_version') ?? null,
        timezone: strField(data, 'timezone') ?? null,
      };
    } catch (error) {
      const err = error instanceof TwbApiError ? error : new TwbApiError(classifyError(error));
      return { ok: false, code: err.code, message: err.message };
    }
  }

  static async loginWithPassword(
    baseUrl: string,
    username: string,
    password: string,
    options?: ApiClientOptions & { code?: string },
  ): Promise<LoginResult> {
    const client = new ApiClient(normalizeServerUrl(baseUrl), null, options);
    const payload: Record<string, unknown> = { username, password, token: true };
    if (options?.code) payload.code = options.code;
    try {
      const data = await client.request<Record<string, unknown>>('POST', '/api/v1/auth/login', payload);
      if (data.second_step === true || data.requires_2fa === true) {
        const tempToken = strField(data, 'temp_token');
        return {
          ok: false,
          code: 'REQUIRES_2FA',
          requires_2fa: true,
          temp_token: tempToken,
          message: strField(data, 'message') ?? 'Enter your two-factor authentication code.',
        };
      }
      const token = strField(data, 'token');
      if (!token || !token.startsWith('tt_')) {
        return { ok: false, code: 'INVALID_RESPONSE', message: 'Sign-in did not return a valid API token.' };
      }
      return { ok: true, token };
    } catch (error) {
      const err = error instanceof TwbApiError ? error : new TwbApiError(classifyError(error));
      const data = asRecord(err.data);
      if (err.status === 403 && (data?.requires_2fa || data?.second_step) && strField(data, 'temp_token')) {
        return {
          ok: false,
          code: 'REQUIRES_2FA',
          requires_2fa: true,
          temp_token: strField(data, 'temp_token'),
          message: strField(data, 'error') ?? 'Two-factor authentication required.',
        };
      }
      return { ok: false, code: err.code, message: err.message, status: err.status };
    }
  }

  static async verifyLogin2fa(
    baseUrl: string,
    tempToken: string,
    code: string,
    options?: ApiClientOptions,
  ): Promise<LoginResult> {
    const client = new ApiClient(normalizeServerUrl(baseUrl), null, options);
    try {
      const data = await client.request<Record<string, unknown>>('POST', '/api/v1/auth/2fa/verify', {
        temp_token: tempToken,
        code,
      });
      const token = strField(data, 'token');
      if (!token || !token.startsWith('tt_')) {
        return { ok: false, code: 'INVALID_RESPONSE', message: 'Verification did not return a valid API token.' };
      }
      return { ok: true, token };
    } catch (error) {
      const err = error instanceof TwbApiError ? error : new TwbApiError(classifyError(error));
      return { ok: false, code: err.code, message: err.message, status: err.status };
    }
  }

  async validateSession(): Promise<SessionResult> {
    try {
      const data = await this.request<{ user?: UserInfo }>('GET', '/api/v1/users/me');
      if (data.user) return { ok: true, user: data.user };
      return { ok: true };
    } catch (error) {
      const err = error instanceof TwbApiError ? error : new TwbApiError(classifyError(error));
      if (err.status === 403) {
        try {
          await this.getTimerStatus();
          return { ok: true };
        } catch (fallbackError) {
          const ferr =
            fallbackError instanceof TwbApiError ? fallbackError : new TwbApiError(classifyError(fallbackError));
          return { ok: false, code: ferr.code, message: ferr.message, status: ferr.status };
        }
      }
      return { ok: false, code: err.code, message: err.message, status: err.status };
    }
  }

  getTimerStatus(): Promise<TimerStatusResponse> {
    return this.request<TimerStatusResponse>('GET', '/api/v1/timer/status');
  }

  startTimer(params: { projectId?: number | null; clientId?: number | null; taskId?: number | null; notes?: string }): Promise<Record<string, unknown>> {
    const body: Record<string, unknown> = {};
    if (params.projectId) body.project_id = params.projectId;
    if (params.clientId) body.client_id = params.clientId;
    if (params.taskId) body.task_id = params.taskId;
    if (params.notes) body.notes = params.notes;
    return this.request('POST', '/api/v1/timer/start', body);
  }

  pauseTimer(): Promise<Record<string, unknown>> {
    return this.request('POST', '/api/v1/timer/pause');
  }

  resumeTimer(): Promise<Record<string, unknown>> {
    return this.request('POST', '/api/v1/timer/resume');
  }

  stopTimer(params: { stopTime?: string | null } = {}): Promise<Record<string, unknown>> {
    const body = params.stopTime ? { stop_time: params.stopTime } : undefined;
    return this.request('POST', '/api/v1/timer/stop', body);
  }

  sendHeartbeat(): Promise<Record<string, unknown>> {
    return this.request('POST', '/api/v1/timer/heartbeat');
  }

  idleResponse(answer: 'yes' | 'stop' | 'trim', notifiedAt?: string | null): Promise<Record<string, unknown>> {
    const body: Record<string, unknown> = { answer };
    if (notifiedAt) body.notified_at = notifiedAt;
    return this.request('POST', '/api/v1/timer/idle-response', body);
  }

  getProjects(params: { status?: string; client_id?: number; page?: number; per_page?: number } = {}): Promise<{ projects?: ProjectItem[]; pagination?: PaginationInfo }> {
    const qs = new URLSearchParams();
    if (params.status) qs.set('status', params.status);
    if (params.client_id) qs.set('client_id', String(params.client_id));
    if (params.page) qs.set('page', String(params.page));
    if (params.per_page) qs.set('per_page', String(params.per_page));
    const q = qs.toString();
    return this.request('GET', `/api/v1/projects${q ? `?${q}` : ''}`);
  }

  async getAllProjects(params: { status?: string; client_id?: number; per_page?: number } = {}): Promise<{ projects: ProjectItem[] }> {
    const perPage = params.per_page ?? 100;
    let page = 1;
    const byId = new Map<number, ProjectItem>();
    while (true) {
      const resp = await this.getProjects({ ...params, per_page: perPage, page });
      for (const project of resp.projects ?? []) {
        if (!byId.has(project.id)) byId.set(project.id, project);
      }
      const pages = resp.pagination?.pages ?? 1;
      if (page >= pages) break;
      page += 1;
    }
    return { projects: Array.from(byId.values()) };
  }

  createProject(params: { name: string; clientId?: number | null; description?: string }): Promise<{ project?: ProjectItem }> {
    const body: Record<string, unknown> = { name: params.name };
    if (params.clientId) body.client_id = params.clientId;
    if (params.description) body.description = params.description;
    return this.request('POST', '/api/v1/projects', body);
  }

  getTasks(params: { project_id?: number; status?: string; page?: number; per_page?: number } = {}): Promise<{ tasks?: TaskItem[]; pagination?: PaginationInfo }> {
    const qs = new URLSearchParams();
    if (params.project_id) qs.set('project_id', String(params.project_id));
    if (params.status) qs.set('status', params.status);
    if (params.page) qs.set('page', String(params.page));
    if (params.per_page) qs.set('per_page', String(params.per_page));
    const q = qs.toString();
    return this.request('GET', `/api/v1/tasks${q ? `?${q}` : ''}`);
  }

  async getAllTasks(params: { project_id?: number; status?: string; per_page?: number } = {}): Promise<{ tasks: TaskItem[] }> {
    const perPage = Math.min(100, params.per_page ?? 100);
    let page = 1;
    const byId = new Map<number, TaskItem>();
    while (true) {
      const resp = await this.getTasks({ ...params, per_page: perPage, page });
      for (const task of resp.tasks ?? []) {
        if (!byId.has(task.id)) byId.set(task.id, task);
      }
      const pages = resp.pagination?.pages ?? 1;
      if (page >= pages) break;
      page += 1;
    }
    return { tasks: Array.from(byId.values()) };
  }

  createTask(params: { name: string; projectId: number; description?: string }): Promise<{ task?: TaskItem }> {
    const body: Record<string, unknown> = { name: params.name, project_id: params.projectId };
    if (params.description) body.description = params.description;
    return this.request('POST', '/api/v1/tasks', body);
  }

  getClients(params: { page?: number; per_page?: number } = {}): Promise<{ clients?: ClientItem[]; pagination?: PaginationInfo }> {
    const qs = new URLSearchParams();
    if (params.page) qs.set('page', String(params.page));
    if (params.per_page) qs.set('per_page', String(params.per_page));
    const q = qs.toString();
    return this.request('GET', `/api/v1/clients${q ? `?${q}` : ''}`);
  }

  async getAllClients(params: { per_page?: number } = {}): Promise<{ clients: ClientItem[] }> {
    const perPage = Math.min(100, params.per_page ?? 100);
    let page = 1;
    const byId = new Map<number, ClientItem>();
    while (true) {
      const resp = await this.getClients({ per_page: perPage, page });
      for (const client of resp.clients ?? []) {
        if (!byId.has(client.id)) byId.set(client.id, client);
      }
      const pages = resp.pagination?.pages ?? 1;
      if (page >= pages) break;
      page += 1;
    }
    return { clients: Array.from(byId.values()) };
  }

  createClient(params: { name: string; email?: string; contact_person?: string }): Promise<{ client?: ClientItem }> {
    const body: Record<string, unknown> = { name: params.name };
    if (params.email) body.email = params.email;
    if (params.contact_person) body.contact_person = params.contact_person;
    return this.request('POST', '/api/v1/clients', body);
  }

  getFavoriteProjects(): Promise<{ projects?: ProjectItem[] }> {
    return this.request('GET', '/api/v1/users/me/favorites/projects');
  }
}

export function elapsedSecondsFromTimer(timer: Partial<TimerRecord> | null | undefined, now: number = Date.now()): number {
  if (!timer?.start_time) return 0;
  const start = Date.parse(timer.start_time);
  if (Number.isNaN(start)) return 0;
  const endRef = timer.paused_at ? Date.parse(timer.paused_at) : now;
  if (Number.isNaN(endRef)) return 0;
  const breakSec = Number(timer.break_seconds ?? 0);
  return Math.max(0, Math.floor((endRef - start) / 1000) - breakSec);
}

export function formatElapsedHhMm(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds || 0));
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  return `${String(hours).padStart(2, '0')}h:${String(minutes).padStart(2, '0')}m`;
}

export function formatBadgeText(totalSeconds: number): string {
  const s = Math.max(0, Math.floor(totalSeconds || 0));
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  if (hours >= 10) return `${hours}h`;
  if (hours > 0) return `${hours}:${String(minutes).padStart(2, '0')}`;
  return `:${String(minutes).padStart(2, '0')}`;
}
