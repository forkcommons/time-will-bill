/**
 * Options page controller: server URL + password/TOTP login or API token,
 * optional host permissions, active-tab suggestion toggle, and theme.
 */

import { ApiClient, normalizeServerUrl, originFromServerUrl } from './lib/api';
import { ensureHostPermission, tryGetExtensionApi, type ExtensionApi } from './lib/browser';

function byId<T extends HTMLElement>(id: string): T {
  const el = document.getElementById(id);
  if (!el) throw new Error(`Missing element #${id}`);
  return el as T;
}

export function initOptions(api: ExtensionApi, fetchImpl?: typeof fetch): void {
  const els = {
    serverUrl: byId<HTMLInputElement>('server-url'),
    username: byId<HTMLInputElement>('username'),
    password: byId<HTMLInputElement>('password'),
    apiToken: byId<HTMLInputElement>('api-token'),
    loginBtn: byId<HTMLButtonElement>('login-btn'),
    tokenBtn: byId<HTMLButtonElement>('token-btn'),
    disconnectBtn: byId<HTMLButtonElement>('disconnect-btn'),
    message: byId<HTMLDivElement>('message'),
    extVersion: document.getElementById('ext-version'),
    statusLine: byId<HTMLDivElement>('status-line'),
    loginSection: byId<HTMLDivElement>('login-section'),
    totpSection: byId<HTMLDivElement>('totp-section'),
    totpCode: byId<HTMLInputElement>('totp-code'),
    totpBtn: byId<HTMLButtonElement>('totp-btn'),
    totpCancelBtn: byId<HTMLButtonElement>('totp-cancel-btn'),
    suggestFromTab: byId<HTMLInputElement>('suggest-from-tab'),
    themePref: byId<HTMLSelectElement>('theme-pref'),
  };

  let pending2fa: { serverUrl: string; tempToken: string } | null = null;

  const manifestVersion = api.runtime.getManifest?.()?.version ?? '0.1.1';
  if (els.extVersion) els.extVersion.textContent = `v${manifestVersion}`;

  function applyTheme(pref: unknown): void {
    const root = document.documentElement;
    if (pref === 'light' || pref === 'dark') {
      root.setAttribute('data-theme', pref);
    } else {
      root.removeAttribute('data-theme');
    }
  }

  function showMessage(text: string, kind: 'error' | 'success' = 'error'): void {
    els.message.textContent = text;
    els.message.className = kind === 'success' ? 'success' : 'error';
    els.message.classList.remove('hidden');
  }

  function clearMessage(): void {
    els.message.classList.add('hidden');
    els.message.textContent = '';
  }

  function showTotpStep(serverUrl: string, tempToken: string): void {
    pending2fa = { serverUrl, tempToken };
    els.loginSection.classList.add('hidden');
    els.totpSection.classList.remove('hidden');
    els.totpCode.value = '';
    els.totpCode.focus();
  }

  function hideTotpStep(): void {
    pending2fa = null;
    els.totpSection.classList.add('hidden');
    els.loginSection.classList.remove('hidden');
    els.totpCode.value = '';
  }

  async function requestHostAccess(serverUrl: string): Promise<{ ok: boolean; message?: string }> {
    const originPattern = originFromServerUrl(serverUrl);
    if (!originPattern) return { ok: false, message: 'Server URL is not valid.' };
    return ensureHostPermission(api, originPattern);
  }

  async function persistSession(serverUrl: string, token: string): Promise<void> {
    await api.storage.local.set({
      server_url: normalizeServerUrl(serverUrl),
      api_token: token,
      logged_out: false,
    });
    void api.runtime.sendMessage({ type: 'refresh_timer' }).catch(() => undefined);
  }

  async function updateStatus(): Promise<void> {
    const data = await api.storage.local.get([
      'server_url',
      'api_token',
      'logged_out',
      'suggest_from_tab',
      'theme_pref',
    ]);
    const serverUrl = typeof data.server_url === 'string' ? data.server_url : '';
    const token = typeof data.api_token === 'string' ? data.api_token : '';
    const theme = typeof data.theme_pref === 'string' ? data.theme_pref : 'system';
    if (serverUrl) els.serverUrl.value = serverUrl;
    els.suggestFromTab.checked = Boolean(data.suggest_from_tab);
    els.themePref.value = theme;
    applyTheme(theme);

    if (!serverUrl || !token || data.logged_out) {
      els.statusLine.textContent = 'Not connected.';
      return;
    }
    const client = new ApiClient(serverUrl, token, { fetchImpl });
    const session = await client.validateSession();
    if (session.ok) {
      const who = session.user?.username ?? session.user?.email ?? 'signed in';
      els.statusLine.textContent = `Connected to ${serverUrl} as ${who}.`;
    } else {
      els.statusLine.textContent = `Saved credentials for ${serverUrl}, but validation failed: ${session.message ?? 'unknown error'}`;
    }
  }

  async function finishWithToken(serverUrl: string, token: string): Promise<boolean> {
    const client = new ApiClient(serverUrl, token, { fetchImpl });
    const session = await client.validateSession();
    if (!session.ok) {
      showMessage(session.message ?? 'Session validation failed.');
      return false;
    }
    await persistSession(serverUrl, token);
    els.password.value = '';
    hideTotpStep();
    showMessage('Connected successfully.', 'success');
    await updateStatus();
    return true;
  }

  async function connectWithPassword(): Promise<void> {
    clearMessage();
    const serverUrl = normalizeServerUrl(els.serverUrl.value);
    const username = els.username.value.trim();
    const password = els.password.value;
    if (!serverUrl || !username || !password) {
      showMessage('Server URL, username, and password are required.');
      return;
    }

    els.loginBtn.disabled = true;
    try {
      const access = await requestHostAccess(serverUrl);
      if (!access.ok) {
        showMessage(access.message ?? 'Permission denied.');
        return;
      }
      const info = await ApiClient.testPublicServerInfo(serverUrl, { fetchImpl });
      if (!info.ok) {
        showMessage(info.message ?? 'Could not reach Time Will Bill server.');
        return;
      }
      const login = await ApiClient.loginWithPassword(serverUrl, username, password, { fetchImpl });
      if (login.requires_2fa && login.temp_token) {
        showTotpStep(serverUrl, login.temp_token);
        showMessage('Enter your two-factor authentication code.', 'success');
        return;
      }
      if (!login.ok || !login.token) {
        showMessage(login.message ?? 'Sign-in failed.');
        return;
      }
      await finishWithToken(serverUrl, login.token);
    } finally {
      els.loginBtn.disabled = false;
    }
  }

  async function verifyTotp(): Promise<void> {
    clearMessage();
    if (!pending2fa) {
      hideTotpStep();
      return;
    }
    const code = els.totpCode.value.trim();
    if (!code) {
      showMessage('Enter the authentication code.');
      return;
    }
    els.totpBtn.disabled = true;
    try {
      const result = await ApiClient.verifyLogin2fa(pending2fa.serverUrl, pending2fa.tempToken, code, { fetchImpl });
      if (!result.ok || !result.token) {
        showMessage(result.message ?? 'Verification failed.');
        return;
      }
      await finishWithToken(pending2fa.serverUrl, result.token);
    } finally {
      els.totpBtn.disabled = false;
    }
  }

  async function connectWithToken(): Promise<void> {
    clearMessage();
    const serverUrl = normalizeServerUrl(els.serverUrl.value);
    const token = els.apiToken.value.trim();
    if (!serverUrl || !token) {
      showMessage('Server URL and API token are required.');
      return;
    }
    if (!token.startsWith('tt_')) {
      showMessage('Token must start with tt_.');
      return;
    }
    els.tokenBtn.disabled = true;
    try {
      const access = await requestHostAccess(serverUrl);
      if (!access.ok) {
        showMessage(access.message ?? 'Permission denied.');
        return;
      }
      const info = await ApiClient.testPublicServerInfo(serverUrl, { fetchImpl });
      if (!info.ok) {
        showMessage(info.message ?? 'Could not reach Time Will Bill server.');
        return;
      }
      const ok = await finishWithToken(serverUrl, token);
      if (ok) els.apiToken.value = '';
    } finally {
      els.tokenBtn.disabled = false;
    }
  }

  async function disconnect(): Promise<void> {
    clearMessage();
    hideTotpStep();
    await api.storage.local.set({
      api_token: null,
      logged_out: true,
      last_timer_status: { active: false, timer: null },
    });
    await api.storage.local.remove([
      'needs_review_notified_for',
      'idle_timeout_minutes',
      'idle_unanswered_action',
      'idle_grace_active',
      'idle_prompt_token',
    ]);
    void api.runtime.sendMessage({ type: 'refresh_timer' }).catch(() => undefined);
    showMessage('Disconnected.', 'success');
    await updateStatus();
  }

  els.loginBtn.addEventListener('click', () => void connectWithPassword());
  els.totpBtn.addEventListener('click', () => void verifyTotp());
  els.totpCancelBtn.addEventListener('click', () => {
    clearMessage();
    hideTotpStep();
  });
  els.totpCode.addEventListener('keydown', (event) => {
    if (event.key === 'Enter') {
      event.preventDefault();
      void verifyTotp();
    }
  });
  els.tokenBtn.addEventListener('click', () => void connectWithToken());
  els.disconnectBtn.addEventListener('click', () => void disconnect());
  els.suggestFromTab.addEventListener('change', () => {
    const enabled = els.suggestFromTab.checked;
    void (async () => {
      if (enabled) {
        try {
          const granted = await api.permissions.request({ permissions: ['activeTab'] });
          if (!granted) {
            els.suggestFromTab.checked = false;
            showMessage('activeTab permission is required for URL suggestions.');
            return;
          }
        } catch {
          // Firefox may grant activeTab implicitly from popup interactions.
        }
      }
      await api.storage.local.set({ suggest_from_tab: els.suggestFromTab.checked });
    })();
  });
  els.themePref.addEventListener('change', () => {
    const theme = els.themePref.value || 'system';
    applyTheme(theme);
    void api.storage.local.set({ theme_pref: theme });
  });

  void updateStatus();
}

const runtimeApi = tryGetExtensionApi();
if (runtimeApi && typeof document !== 'undefined' && document.getElementById('login-btn')) {
  initOptions(runtimeApi);
}
