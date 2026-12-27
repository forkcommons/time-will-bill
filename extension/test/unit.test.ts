import { describe, expect, it, vi } from 'vitest';
import {
  ApiClient,
  buildAuthHeaders,
  classifyError,
  elapsedSecondsFromTimer,
  formatBadgeText,
  formatElapsedHhMm,
  normalizeServerUrl,
  originFromServerUrl,
} from '../src/lib/api';
import { ensureHostPermission, queryIdleState, type ExtensionApi, type IdleState } from '../src/lib/browser';
import { suggestProjectFromUrl } from '../src/lib/url_suggest';
import {
  IDLE_NOTIFICATION_ID,
  NEEDS_REVIEW_NOTIFICATION_ID,
  createBackgroundController,
} from '../src/background';

function createMockExtensionApi(initialIdle: IdleState = 'active'): {
  api: ExtensionApi;
  store: Record<string, unknown>;
  badge: { text: string; color: string; title: string; icon: Record<number, string> };
  notifications: Array<{ id: string; title: string; message: string }>;
} {
  const store: Record<string, unknown> = {};
  const badge = { text: '', color: '', title: '', icon: {} as Record<number, string> };
  const notifications: Array<{ id: string; title: string; message: string }> = [];
  const alarms = new Map<string, { name: string }>();

  const api: ExtensionApi = {
    storage: {
      local: {
        async get(keys) {
          if (!keys) return { ...store };
          const list = Array.isArray(keys) ? keys : typeof keys === 'string' ? [keys] : Object.keys(keys);
          const out: Record<string, unknown> = {};
          for (const key of list) {
            if (key in store) out[key] = store[key];
          }
          return out;
        },
        async set(items) {
          Object.assign(store, items);
        },
        async remove(keys) {
          const list = Array.isArray(keys) ? keys : [keys];
          for (const key of list) delete store[key];
        },
      },
      onChanged: { addListener: () => undefined },
    },
    alarms: {
      async get(name) {
        return alarms.get(name);
      },
      create(name) {
        alarms.set(name, { name });
      },
      async clear(name) {
        return alarms.delete(name);
      },
      onAlarm: { addListener: () => undefined },
    },
    idle: {
      setDetectionInterval: () => undefined,
      queryState: (_sec, cb) => cb?.(initialIdle),
      onStateChanged: { addListener: () => undefined },
    },
    notifications: {
      async create(id, opts) {
        notifications.push({ id, title: opts.title, message: opts.message });
        return id;
      },
      async clear() {
        return true;
      },
      onButtonClicked: { addListener: () => undefined },
      onClicked: { addListener: () => undefined },
    },
    action: {
      setBadgeText: ({ text }) => {
        badge.text = text;
      },
      setBadgeBackgroundColor: ({ color }) => {
        badge.color = color;
      },
      setIcon: ({ path }) => {
        badge.icon = path;
      },
      setTitle: ({ title }) => {
        badge.title = title;
      },
    },
    runtime: {
      onInstalled: { addListener: () => undefined },
      onStartup: { addListener: () => undefined },
      onMessage: { addListener: () => undefined },
      onConnect: { addListener: () => undefined },
      sendMessage: async () => ({ ok: true }),
      connect: () => ({ name: 'popup-keepalive', onDisconnect: { addListener: () => undefined } }),
      openOptionsPage: () => undefined,
    },
    tabs: {
      create: async () => ({}),
      query: async () => [],
    },
    permissions: {
      contains: async () => false,
      request: async () => true,
    },
  };

  return { api, store, badge, notifications };
}

describe('api helpers', () => {
  it('normalizes URLs, origins, headers, and formats durations', () => {
    expect(normalizeServerUrl('time.example.com///')).toBe('https://time.example.com');
    expect(normalizeServerUrl('http://127.0.0.1:8088/')).toBe('http://127.0.0.1:8088');
    expect(originFromServerUrl('http://127.0.0.1:8088/app')).toBe('http://127.0.0.1:8088/*');
    expect(buildAuthHeaders('tt_abc')).toEqual({
      Accept: 'application/json',
      'x-twb': '1',
      Authorization: 'Bearer tt_abc',
    });
    expect(formatElapsedHhMm(3665)).toBe('01h:01m');
    expect(formatBadgeText(65)).toBe(':01');
    expect(formatBadgeText(3720)).toBe('1:02');
    expect(formatBadgeText(36000)).toBe('10h');
    expect(
      elapsedSecondsFromTimer(
        { start_time: '2026-12-27T10:00:00Z', paused_at: '2026-12-27T11:00:00Z', break_seconds: 300 },
        Date.parse('2026-12-27T12:00:00Z'),
      ),
    ).toBe(3300);
    expect(classifyError(null, { status: 401 }, {}).code).toBe('UNAUTHORIZED');
    expect(classifyError(null, { status: 403 }, { requires_2fa: true }).code).toBe('REQUIRES_2FA');
  });

  it('requests optional host permissions cleanly', async () => {
    const { api } = createMockExtensionApi();
    expect(await ensureHostPermission(api, 'http://127.0.0.1:8088/*')).toEqual({ ok: true });
    api.permissions.request = async () => false;
    const denied = await ensureHostPermission(api, 'http://127.0.0.1:8088/*');
    expect(denied.ok).toBe(false);
  });

  it('sends login token request with x-twb header and handles 2FA', async () => {
    const fetchMock = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ token: 'tt_test_123' }), { status: 200 }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ second_step: true, temp_token: 'tmp_1' }), { status: 200 }),
      );

    const ok = await ApiClient.loginWithPassword('http://127.0.0.1:8088', 'alice', 'secret123', {
      fetchImpl: fetchMock,
    });
    expect(ok).toEqual({ ok: true, token: 'tt_test_123' });
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('http://127.0.0.1:8088/api/v1/auth/login');
    expect(JSON.parse(String(init?.body))).toEqual({ username: 'alice', password: 'secret123', token: true });
    expect((init?.headers as Record<string, string>)['x-twb']).toBe('1');

    const twoFa = await ApiClient.loginWithPassword('http://127.0.0.1:8088', 'alice', 'secret123', {
      fetchImpl: fetchMock,
    });
    expect(twoFa.requires_2fa).toBe(true);
    expect(twoFa.temp_token).toBe('tmp_1');
  });
});

describe('url suggestion', () => {
  it('matches project name or code tokens against active tab URL', () => {
    const projects = [
      { id: 1, name: 'Internal Admin', code: 'INT' },
      { id: 2, name: 'Acme Website Redesign', code: 'ACME' },
    ];
    expect(suggestProjectFromUrl('https://github.com/org/acme-redesign/issues/5', projects)?.id).toBe(2);
    expect(suggestProjectFromUrl('https://github.com/org/integration', projects)).toBeNull();
    expect(suggestProjectFromUrl('https://example.com/unrelated', projects)).toBeNull();
    expect(suggestProjectFromUrl(null, projects)).toBeNull();
  });
});

describe('cross-browser idle & paused timer safeguards', () => {
  it('supports Firefox promise-based idle.queryState and skips heartbeats while paused', async () => {
    const env = createMockExtensionApi('active');
    env.api.idle.queryState = (async () => 'idle') as unknown as ExtensionApi['idle']['queryState'];
    expect(await queryIdleState(env.api, 15)).toBe('idle');

    const pausedCalls: string[] = [];
    const fetchPaused = vi.fn<typeof fetch>(async (url) => {
      const p = new URL(String(url)).pathname;
      pausedCalls.push(p);
      return new Response(
        JSON.stringify({
          active: true,
          timer: { id: 1, project_name: 'Alpha', start_time: new Date().toISOString(), paused: true },
        }),
        { status: 200 },
      );
    });
    const pausedEnv = createMockExtensionApi('active');
    pausedEnv.store.server_url = 'http://127.0.0.1:8088';
    pausedEnv.store.api_token = 'tt_abc';
    await createBackgroundController(pausedEnv.api, fetchPaused).refreshTimerStatus(true);
    expect(pausedCalls).not.toContain('/api/v1/timer/heartbeat');

    // Also verify sendServerHeartbeat does NOT clear or heartbeat when idle_notified is active.
    const hbFetch = vi.fn<typeof fetch>();
    const flaggedEnv = createMockExtensionApi('active');
    flaggedEnv.store.server_url = 'http://127.0.0.1:8088';
    flaggedEnv.store.api_token = 'tt_abc';
    flaggedEnv.store.last_timer_status = { active: true, idle_notified: true, timer: { id: 1, idle_notified: true } };
    await createBackgroundController(flaggedEnv.api, hbFetch).sendServerHeartbeat();
    expect(hbFetch).not.toHaveBeenCalled();
  });
});

describe('background service worker', () => {
  it('gates heartbeat on OS active state and only prompts on server idle_notified', async () => {
    const called: string[] = [];
    const fetchActive = vi.fn<typeof fetch>(async (url) => {
      const path = new URL(String(url)).pathname;
      called.push(path);
      if (path === '/api/v1/timer/status') {
        return new Response(
          JSON.stringify({
            active: true,
            idle_notified: false,
            needs_review: false,
            idle_timeout_minutes: 20,
            timer: { id: 9, project_name: 'Alpha', start_time: new Date(Date.now() - 120_000).toISOString() },
          }),
          { status: 200 },
        );
      }
      return new Response(null, { status: 204 });
    });

    const activeEnv = createMockExtensionApi('active');
    activeEnv.store.server_url = 'http://127.0.0.1:8088';
    activeEnv.store.api_token = 'tt_abc';
    await createBackgroundController(activeEnv.api, fetchActive).refreshTimerStatus(true);
    expect(called).toContain('/api/v1/timer/heartbeat');
    expect(activeEnv.notifications).toHaveLength(0);
    expect(activeEnv.badge.text).toBe(':02');

    // Now simulate OS idle without server idle_notified: NO heartbeat, NO prompt.
    const idleCalls: string[] = [];
    const fetchIdle = vi.fn<typeof fetch>(async (url) => {
      const path = new URL(String(url)).pathname;
      idleCalls.push(path);
      return new Response(
        JSON.stringify({
          active: true,
          idle_notified: false,
          needs_review: false,
          timer: { id: 9, project_name: 'Alpha', start_time: new Date().toISOString() },
        }),
        { status: 200 },
      );
    });
    const idleEnv = createMockExtensionApi('idle');
    idleEnv.store.server_url = 'http://127.0.0.1:8088';
    idleEnv.store.api_token = 'tt_abc';
    await createBackgroundController(idleEnv.api, fetchIdle).refreshTimerStatus(true);
    expect(idleCalls).not.toContain('/api/v1/timer/heartbeat');
    expect(idleEnv.notifications).toHaveLength(0);

    // Server sets idle_notified=true -> shows prompt and posts answer via idle-response.
    const promptCalls: Array<{ path: string; body: string }> = [];
    const fetchPrompt = vi.fn<typeof fetch>(async (url, init) => {
      const path = new URL(String(url)).pathname;
      promptCalls.push({ path, body: String(init?.body ?? '') });
      if (path === '/api/v1/timer/status') {
        return new Response(
          JSON.stringify({
            active: true,
            idle_notified: true,
            needs_review: false,
            timer: {
              id: 9,
              project_name: 'Alpha',
              start_time: new Date().toISOString(),
              idle_notified: true,
              idle_notified_at: '2026-12-27T12:00:00Z',
            },
          }),
          { status: 200 },
        );
      }
      return new Response(JSON.stringify({ ok: true }), { status: 200 });
    });
    const promptEnv = createMockExtensionApi('idle');
    promptEnv.store.server_url = 'http://127.0.0.1:8088';
    promptEnv.store.api_token = 'tt_abc';
    const ctrl = createBackgroundController(promptEnv.api, fetchPrompt);
    await ctrl.refreshTimerStatus(true);
    expect(promptEnv.notifications.some((n) => n.id === IDLE_NOTIFICATION_ID)).toBe(true);
    expect(promptCalls.some((c) => c.path === '/api/v1/timer/stop')).toBe(false);

    await ctrl.answerIdlePrompt('yes');
    const answerCall = promptCalls.find((c) => c.path === '/api/v1/timer/idle-response');
    expect(answerCall).toBeTruthy();
    expect(JSON.parse(answerCall!.body)).toEqual({
      answer: 'yes',
      notified_at: '2026-12-27T12:00:00Z',
    });

    await ctrl.notifyNeedsReview({ id: 9, start_time: new Date().toISOString() });
    expect(promptEnv.notifications.some((n) => n.id === NEEDS_REVIEW_NOTIFICATION_ID)).toBe(true);
  });
});
