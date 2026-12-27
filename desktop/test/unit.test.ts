import { describe, expect, it, vi } from 'vitest';
import {
  ConnectionManager,
  classifyConnectionError,
  validateServerUrl,
} from '../src/connection/connection_manager';
import { CONNECTION_STATE } from '../src/connection/connection_state';
import {
  isRetryableTransportOrServer,
  runWithIdempotentRetry,
} from '../src/connection/request_policy';
import {
  startTimerWithReconcile,
  stopTimerWithReconcile,
} from '../src/connection/timer_operations';
import { t } from '../src/i18n/i18n';
import { DesktopApiClient, DesktopApiError } from '../src/services/api';
import { clearDiagnostics, getDiagnostics, recordDiagnostic } from '../src/services/diagnostics';
import { DesktopStore } from '../src/services/store';
import { SyncEngine } from '../src/sync/syncEngine';
import { createMemoryStore } from '../src/shared/config';
import { elapsedSeconds, formatElapsedClock, formatMoney } from '../src/utils/format';
import { clamp, nonEmpty } from '../src/utils/helpers';

describe('connection and retry policy', () => {
  it('validates URLs and classifies TLS and network errors', () => {
    expect(validateServerUrl('http://127.0.0.1:8088/')).toEqual({
      ok: true,
      url: 'http://127.0.0.1:8088',
    });
    expect(validateServerUrl('ftp://bad').ok).toBe(false);
    expect(classifyConnectionError(new Error('TLS certificate invalid')).state).toBe(
      CONNECTION_STATE.ERROR,
    );
    expect(classifyConnectionError(new Error('Server not reachable')).state).toBe(
      CONNECTION_STATE.OFFLINE,
    );

    const mgr = new ConnectionManager();
    const states: string[] = [];
    mgr.subscribe((s) => states.push(s));
    mgr.transition(CONNECTION_STATE.CONNECTED);
    expect(mgr.getState()).toBe(CONNECTION_STATE.CONNECTED);
    expect(states).toEqual([CONNECTION_STATE.CONNECTED]);
  });

  it('retries only idempotent GET/HEAD requests on transient errors', async () => {
    expect(isRetryableTransportOrServer({ status: 503 })).toBe(true);
    expect(isRetryableTransportOrServer({ status: 400 })).toBe(false);

    let getAttempts = 0;
    const result = await runWithIdempotentRetry(
      'GET',
      async () => {
        getAttempts += 1;
        if (getAttempts < 2) throw { status: 503 };
        return 'ok';
      },
      { sleep: async () => undefined },
    );
    expect(result).toBe('ok');
    expect(getAttempts).toBe(2);

    let postAttempts = 0;
    await expect(
      runWithIdempotentRetry(
        'POST',
        async () => {
          postAttempts += 1;
          throw { status: 503 };
        },
        { sleep: async () => undefined },
      ),
    ).rejects.toBeTruthy();
    expect(postAttempts).toBe(1);
  });

  it('reconciles ambiguous start and stop timer failures', async () => {
    const startClient = {
      startTimer: vi.fn(async () => {
        throw new DesktopApiError('NETWORK', 'dropped');
      }),
      getTimerStatus: vi.fn(async () => ({
        active: true,
        timer: { id: 12, start_time: new Date().toISOString() },
      })),
    };
    const started = await startTimerWithReconcile(startClient, { projectId: 1 });
    expect(started.reconciled).toBe(true);
    expect(started.timer?.id).toBe(12);

    const stopClient = {
      stopTimer: vi.fn(async () => {
        throw new DesktopApiError('no_active_timer', 'none', 400);
      }),
      getTimerStatus: vi.fn(async () => ({ active: false, timer: null })),
    };
    const stopped = await stopTimerWithReconcile(stopClient);
    expect(stopped.reconciled).toBe(true);
    // Verify real HTTP error payload parsing ({ code: "no_active_timer" }) and 403 2FA.
    const realErrFetch = vi.fn<typeof fetch>()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ error: 'No active timer', code: 'no_active_timer' }), { status: 400 }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ error: '2FA required', requires_2fa: true, temp_token: 'tmp_2fa' }), {
          status: 403,
        }),
      );
    const realClient = new DesktopApiClient('http://127.0.0.1:8088', 'tt_tok', { fetchImpl: realErrFetch });
    const realStop = await stopTimerWithReconcile(realClient);
    expect(realStop.reconciled).toBe(true);
    const twoFaLogin = await DesktopApiClient.login('http://127.0.0.1:8088', 'alice', 'pw', {
      fetchImpl: realErrFetch,
    });
    expect(twoFaLogin.requires2fa).toBe(true);
    expect(twoFaLogin.tempToken).toBe('tmp_2fa');
  });
});

describe('services, sync, i18n, and helpers', () => {
  it('syncs server status, handles diagnostics, i18n, store, and formatting', async () => {
    clearDiagnostics();
    recordDiagnostic('info', 'test', 'hello');
    expect(getDiagnostics()).toHaveLength(1);

    const mem = createMemoryStore();
    await mem.set('server_url', 'http://127.0.0.1:8088');
    expect(await mem.get('server_url')).toBe('http://127.0.0.1:8088');

    expect(t('en', 'startTimer')).toBe('Start Timer');
    expect(t('de', 'startTimer')).toBe('Timer starten');
    expect(formatElapsedClock(3661)).toBe('01:01:01');
    expect(formatMoney('12.5', 'EUR')).toBe('EUR 12.50');
    expect(clamp(15, 0, 10)).toBe(10);
    expect(nonEmpty('  ')).toBe('—');
    expect(
      elapsedSeconds(
        { start_time: '2026-12-27T10:00:00Z', paused_at: '2026-12-27T10:10:00Z', break_seconds: 60 },
        Date.parse('2026-12-27T11:00:00Z'),
      ),
    ).toBe(540);

    const fetchMock = vi.fn<typeof fetch>(async (url) => {
      const path = new URL(String(url)).pathname;
      if (path === '/api/v1/timer/status') {
        return new Response(
          JSON.stringify({
            active: true,
            idle_notified: true,
            timer: {
              id: 5,
              project_name: 'Core',
              start_time: new Date().toISOString(),
              idle_notified: true,
              idle_notified_at: '2026-12-27T12:00:00Z',
            },
          }),
          { status: 200 },
        );
      }
      if (path === '/api/v1/projects') return new Response(JSON.stringify({ projects: [] }), { status: 200 });
      if (path === '/api/v1/tasks') return new Response(JSON.stringify({ tasks: [] }), { status: 200 });
      if (path === '/api/v1/expenses') return new Response(JSON.stringify({ expenses: [] }), { status: 200 });
      if (path === '/api/v1/invoices') return new Response(JSON.stringify({ invoices: [] }), { status: 200 });
      return new Response(JSON.stringify({ time_entries: [] }), { status: 200 });
    });

    const store = new DesktopStore();
    const client = new DesktopApiClient('http://127.0.0.1:8088', 'tt_tok', { fetchImpl: fetchMock });
    const engine = new SyncEngine(store, () => client);
    await engine.syncOnce();
    expect(store.getState().connectionState).toBe(CONNECTION_STATE.CONNECTED);
    expect(store.getState().idlePromptToken).toBe('2026-12-27T12:00:00Z');
  });
});
