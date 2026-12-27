/**
 * Typed REST client for Time Will Bill `/api/v1/*`.
 * Uses Bearer `tt_...` API tokens and sends `x-twb: 1` for CSRF-checked endpoints.
 */

import { runWithIdempotentRetry } from '../connection/request_policy';
import { nativeApiRequest } from '../shared/config';

export interface TimerRecord {
  id: number;
  project_id?: number | null;
  project_name?: string | null;
  task_id?: number | null;
  task_name?: string | null;
  client_name?: string | null;
  start_time: string;
  paused?: boolean;
  paused_at?: string | null;
  break_seconds?: number;
  current_duration?: number;
  duration_formatted?: string;
  idle_notified?: boolean;
  idle_notified_at?: string | null;
  needs_review?: boolean;
  notes?: string | null;
}

export interface TimerStatusResponse {
  active: boolean;
  timer: TimerRecord | null;
  idle_timeout_minutes?: number;
  idle_unanswered_action?: string;
  idle_notified?: boolean;
  needs_review?: boolean;
}

export interface ProjectSummary {
  id: number;
  name: string;
  code?: string | null;
  client_id?: number | null;
  client?: string | null;
  client_name?: string | null;
  status?: string;
}

export interface TaskSummary {
  id: number;
  name: string;
  project_id?: number | null;
  status?: string;
}

export interface TimeEntrySummary {
  id: number;
  project_id?: number | null;
  project?: string | null;
  project_name?: string | null;
  task?: string | null;
  task_name?: string | null;
  notes?: string | null;
  work_date?: string | null;
  duration_formatted?: string | null;
  duration_seconds?: number;
}

export interface ExpenseSummary {
  id: number;
  title?: string | null;
  category?: string | null;
  amount?: string | number | null;
  currency_code?: string | null;
  currency?: string | null;
  expense_date?: string | null;
}

export interface InvoiceSummary {
  id: number;
  invoice_number?: string | null;
  client_name?: string | null;
  status?: string | null;
  total_amount?: string | number | null;
  currency_code?: string | null;
  currency?: string | null;
}

export class DesktopApiError extends Error {
  readonly code: string;
  readonly status?: number;
  readonly data?: Record<string, unknown> | null;

  constructor(code: string, message: string, status?: number, data?: Record<string, unknown> | null) {
    super(message);
    this.name = 'DesktopApiError';
    this.code = code;
    this.status = status;
    this.data = data;
  }
}

export function normalizeServerUrl(value: string | null | undefined): string {
  let url = String(value ?? '').trim();
  if (!url) return '';
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(url)) url = `https://${url}`;
  return url.replace(/\/+$/, '');
}

export interface ClientOptions {
  timeoutMs?: number;
  fetchImpl?: typeof fetch;
}

function asRecord(v: unknown): Record<string, unknown> | null {
  return v && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : null;
}

export class DesktopApiClient {
  readonly baseUrl: string;
  readonly token: string | null;
  private readonly timeoutMs: number;
  private readonly fetchImpl: typeof fetch;

  constructor(baseUrl: string, token: string | null = null, options: ClientOptions = {}) {
    this.baseUrl = normalizeServerUrl(baseUrl);
    this.token = token;
    this.timeoutMs = options.timeoutMs ?? 15_000;
    this.fetchImpl = options.fetchImpl ?? globalThis.fetch.bind(globalThis);
  }

  async request<T = Record<string, unknown>>(method: string, path: string, body?: unknown): Promise<T> {
    return runWithIdempotentRetry(method, async () => {
      const fullUrl = `${this.baseUrl}${path}`;
      const bodyStr = body !== undefined ? JSON.stringify(body) : undefined;
      try {
        let status: number;
        let text: string;
        const proxied = await nativeApiRequest({
          method,
          url: fullUrl,
          token: this.token,
          body: bodyStr,
          timeoutMs: this.timeoutMs,
        });
        if (proxied) {
          status = proxied.status;
          text = proxied.body;
        } else {
          const controller = new AbortController();
          const timer = setTimeout(() => controller.abort(), this.timeoutMs);
          try {
            const headers: Record<string, string> = {
              Accept: 'application/json',
              'x-twb': '1',
            };
            if (this.token) headers.Authorization = `Bearer ${this.token}`;
            if (bodyStr !== undefined) headers['Content-Type'] = 'application/json';
            const res = await this.fetchImpl(fullUrl, {
              method,
              headers,
              body: bodyStr,
              signal: controller.signal,
            });
            status = res.status;
            text = await res.text();
          } finally {
            clearTimeout(timer);
          }
        }
        let parsed: unknown = null;
        if (text) {
          try {
            parsed = JSON.parse(text) as unknown;
          } catch {
            parsed = null;
          }
        }
        if (status < 200 || status >= 300) {
          const rec = asRecord(parsed);
          const code =
            (typeof rec?.code === 'string' && rec.code) ||
            (typeof rec?.error_code === 'string' && rec.error_code) ||
            `HTTP_${status}`;
          const msg =
            (typeof rec?.error === 'string' && rec.error) ||
            (typeof rec?.message === 'string' && rec.message) ||
            `Server returned HTTP ${status}`;
          throw new DesktopApiError(code, msg, status, rec);
        }
        return (parsed ?? {}) as T;
      } catch (error) {
        if (error instanceof DesktopApiError) throw error;
        if (error instanceof Error && error.message.startsWith('TIMEOUT:')) {
          throw new DesktopApiError('TIMEOUT', 'Request timed out.');
        }
        if (error instanceof Error && error.name === 'AbortError') {
          throw new DesktopApiError('TIMEOUT', 'Request timed out.');
        }
        throw new DesktopApiError('NETWORK', 'Server not reachable.');
      }
    });
  }

  static async checkServerInfo(baseUrl: string, options?: ClientOptions): Promise<{ ok: boolean; version?: string; message?: string }> {
    const client = new DesktopApiClient(baseUrl, null, options);
    try {
      const info = await client.request<Record<string, unknown>>('GET', '/api/v1/info');
      if (info.api_version !== 'v1' || typeof info.endpoints !== 'object') {
        return { ok: false, message: 'Address did not return a Time Will Bill v1 API response.' };
      }
      return { ok: true, version: typeof info.app_version === 'string' ? info.app_version : undefined };
    } catch (error) {
      return { ok: false, message: error instanceof Error ? error.message : 'Unable to reach server.' };
    }
  }

  static async login(
    baseUrl: string,
    username: string,
    password: string,
    options?: ClientOptions & { code?: string },
  ): Promise<{ ok: boolean; token?: string; requires2fa?: boolean; tempToken?: string; message?: string }> {
    const client = new DesktopApiClient(baseUrl, null, options);
    const body: Record<string, unknown> = { username, password, token: true };
    if (options?.code) body.code = options.code;
    try {
      const data = await client.request<Record<string, unknown>>('POST', '/api/v1/auth/login', body);
      if (data.second_step === true || data.requires_2fa === true) {
        return {
          ok: false,
          requires2fa: true,
          tempToken: typeof data.temp_token === 'string' ? data.temp_token : undefined,
          message: 'Enter your two-factor authentication code.',
        };
      }
      const token = typeof data.token === 'string' ? data.token : '';
      if (!token.startsWith('tt_')) {
        return { ok: false, message: 'Sign-in did not return a valid API token.' };
      }
      return { ok: true, token };
    } catch (error) {
      if (error instanceof DesktopApiError && error.status === 403 && error.data) {
        if (error.data.requires_2fa === true || error.data.second_step === true) {
          return {
            ok: false,
            requires2fa: true,
            tempToken: typeof error.data.temp_token === 'string' ? error.data.temp_token : undefined,
            message:
              typeof error.data.error === 'string'
                ? error.data.error
                : 'Enter your two-factor authentication code.',
          };
        }
      }
      return { ok: false, message: error instanceof Error ? error.message : 'Sign-in failed.' };
    }
  }

  static async verify2fa(
    baseUrl: string,
    tempToken: string,
    code: string,
    options?: ClientOptions,
  ): Promise<{ ok: boolean; token?: string; message?: string }> {
    const client = new DesktopApiClient(baseUrl, null, options);
    try {
      const data = await client.request<Record<string, unknown>>('POST', '/api/v1/auth/2fa/verify', {
        temp_token: tempToken,
        code,
      });
      const token = typeof data.token === 'string' ? data.token : '';
      if (!token.startsWith('tt_')) {
        return { ok: false, message: 'Verification did not return a valid API token.' };
      }
      return { ok: true, token };
    } catch (error) {
      return { ok: false, message: error instanceof Error ? error.message : 'Verification failed.' };
    }
  }

  getTimerStatus(): Promise<TimerStatusResponse> {
    return this.request<TimerStatusResponse>('GET', '/api/v1/timer/status');
  }

  startTimer(params: { projectId: number; taskId?: number | null; notes?: string }): Promise<Record<string, unknown>> {
    const body: Record<string, unknown> = { project_id: params.projectId };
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

  stopTimer(): Promise<Record<string, unknown>> {
    return this.request('POST', '/api/v1/timer/stop');
  }

  sendHeartbeat(): Promise<Record<string, unknown>> {
    return this.request('POST', '/api/v1/timer/heartbeat');
  }

  idleResponse(answer: 'yes' | 'stop' | 'trim', notifiedAt?: string | null): Promise<Record<string, unknown>> {
    const body: Record<string, unknown> = { answer };
    if (notifiedAt) body.notified_at = notifiedAt;
    return this.request('POST', '/api/v1/timer/idle-response', body);
  }

  getProjects(): Promise<{ projects?: ProjectSummary[] }> {
    return this.request('GET', '/api/v1/projects?per_page=100');
  }

  getTasks(projectId?: number): Promise<{ tasks?: TaskSummary[] }> {
    const qs = projectId ? `?project_id=${projectId}&per_page=100` : '?per_page=100';
    return this.request('GET', `/api/v1/tasks${qs}`);
  }

  getTimeEntries(): Promise<{ time_entries?: TimeEntrySummary[]; items?: TimeEntrySummary[] }> {
    return this.request('GET', '/api/v1/time-entries?per_page=50');
  }

  getExpenses(): Promise<{ expenses?: ExpenseSummary[]; items?: ExpenseSummary[] }> {
    return this.request('GET', '/api/v1/expenses?per_page=50');
  }

  getInvoices(): Promise<{ invoices?: InvoiceSummary[]; items?: InvoiceSummary[] }> {
    return this.request('GET', '/api/v1/invoices?per_page=50');
  }
}
