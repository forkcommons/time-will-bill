// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import { enhanceSelect } from '../src/lib/picker';
import { initOptions } from '../src/options';
import { initPopup } from '../src/popup';
import type { ExtensionApi } from '../src/lib/browser';

const srcDir = path.resolve(__dirname, '..', 'src');

function createDomExtApi(initial: Record<string, unknown> = {}): {
  api: ExtensionApi;
  store: Record<string, unknown>;
} {
  const store: Record<string, unknown> = { ...initial };
  const api: ExtensionApi = {
    storage: {
      local: {
        async get(keys) {
          if (!keys) return { ...store };
          const list = Array.isArray(keys) ? keys : typeof keys === 'string' ? [keys] : Object.keys(keys);
          const out: Record<string, unknown> = {};
          for (const key of list) if (key in store) out[key] = store[key];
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
      get: async () => undefined,
      create: () => undefined,
      clear: async () => true,
      onAlarm: { addListener: () => undefined },
    },
    idle: {
      setDetectionInterval: () => undefined,
      queryState: (_s, cb) => cb?.('active'),
      onStateChanged: { addListener: () => undefined },
    },
    notifications: {
      create: async (id) => id,
      clear: async () => true,
      onButtonClicked: { addListener: () => undefined },
      onClicked: { addListener: () => undefined },
    },
    action: {
      setBadgeText: () => undefined,
      setBadgeBackgroundColor: () => undefined,
      setIcon: () => undefined,
      setTitle: () => undefined,
    },
    runtime: {
      onInstalled: { addListener: () => undefined },
      onStartup: { addListener: () => undefined },
      onMessage: { addListener: () => undefined },
      onConnect: { addListener: () => undefined },
      sendMessage: async () => ({ ok: true }),
      connect: () => ({ name: 'popup-keepalive', onDisconnect: { addListener: () => undefined } }),
      openOptionsPage: () => undefined,
      getManifest: () => ({ version: '0.1.1' }),
    },
    tabs: {
      create: async () => ({}),
      query: async () => [{ url: 'https://github.com/acme/portal/pull/42' }],
    },
    permissions: {
      contains: async () => true,
      request: async () => true,
    },
  };
  return { api, store };
}

describe('picker component', () => {
  it('filters options and triggers inline create', () => {
    document.body.innerHTML = '<div><select id="proj"></select></div>';
    const select = document.getElementById('proj') as HTMLSelectElement;
    const opt = document.createElement('option');
    opt.value = '1';
    opt.textContent = 'Website';
    select.appendChild(opt);

    const onCreate = vi.fn();
    enhanceSelect(select, { kind: 'project', canCreate: true, onCreate });
    const input = document.querySelector('.twb-picker-input') as HTMLInputElement;
    input.value = 'Mobile App';
    input.dispatchEvent(new Event('input'));
    const createRow = document.querySelector('.twb-picker-create') as HTMLLIElement;
    expect(createRow.textContent).toContain('Create project');
    createRow.dispatchEvent(new Event('mousedown', { bubbles: true }));
    expect(onCreate).toHaveBeenCalledWith('Mobile App');
  });
});

describe('popup UI', () => {
  it('renders setup prompt when unconfigured and shows running timer when active', async () => {
    document.body.innerHTML = readFileSync(path.join(srcDir, 'popup.html'), 'utf8');
    const unconfigured = createDomExtApi();
    initPopup(unconfigured.api);
    await new Promise((r) => setTimeout(r, 20));
    expect(document.getElementById('need-setup')?.classList.contains('hidden')).toBe(false);

    document.body.innerHTML = readFileSync(path.join(srcDir, 'popup.html'), 'utf8');
    const configured = createDomExtApi({
      server_url: 'http://127.0.0.1:8088',
      api_token: 'tt_demo',
      logged_out: false,
    });
    const fetchMock = vi.fn<typeof fetch>(async () => {
      return new Response(
        JSON.stringify({
          active: true,
          idle_notified: true,
          timer: {
            id: 4,
            project_name: 'Redesign',
            task_name: 'Design',
            start_time: new Date(Date.now() - 60_000).toISOString(),
            idle_notified: true,
          },
        }),
        { status: 200 },
      );
    });
    initPopup(configured.api, fetchMock);
    await new Promise((r) => setTimeout(r, 30));
    expect(document.getElementById('running-view')?.classList.contains('hidden')).toBe(false);
    expect(document.getElementById('ext-version')?.textContent).toBe('v0.1.1');
    expect(document.getElementById('running-project')?.textContent).toBe('Redesign');
    expect(document.getElementById('idle-banner')?.classList.contains('hidden')).toBe(false);
  });
});

describe('options UI', () => {
  it('validates and persists token connection and disconnects cleanly', async () => {
    document.body.innerHTML = readFileSync(path.join(srcDir, 'options.html'), 'utf8');
    const env = createDomExtApi();
    const fetchMock = vi.fn<typeof fetch>(async (url) => {
      const p = new URL(String(url)).pathname;
      if (p === '/api/v1/info') {
        return new Response(
          JSON.stringify({ api_version: 'v1', endpoints: { info: '/api/v1/info' }, setup_required: false }),
          { status: 200 },
        );
      }
      if (p === '/api/v1/users/me') {
        return new Response(JSON.stringify({ user: { id: 1, username: 'scott' } }), { status: 200 });
      }
      return new Response(JSON.stringify({}), { status: 200 });
    });

    initOptions(env.api, fetchMock);
    (document.getElementById('server-url') as HTMLInputElement).value = 'http://127.0.0.1:8088';
    (document.getElementById('api-token') as HTMLInputElement).value = 'tt_saved_token';
    document.getElementById('token-btn')?.click();
    await new Promise((r) => setTimeout(r, 40));

    expect(env.store.api_token).toBe('tt_saved_token');
    expect(document.getElementById('ext-version')?.textContent).toBe('v0.1.1');
    expect(document.getElementById('status-line')?.textContent).toContain('scott');

    document.getElementById('disconnect-btn')?.click();
    await new Promise((r) => setTimeout(r, 30));
    expect(env.store.logged_out).toBe(true);
    expect(env.store.api_token).toBeNull();
  });
});
