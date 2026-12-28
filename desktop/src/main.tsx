import { StrictMode, useEffect, useMemo, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { validateServerUrl } from './connection/connection_manager';
import { CONNECTION_STATE } from './connection/connection_state';
import { startTimerWithReconcile, stopTimerWithReconcile } from './connection/timer_operations';
import type { Locale } from './i18n/i18n';
import { DesktopApiClient } from './services/api';
import { getDiagnostics, recordDiagnostic } from './services/diagnostics';
import { storage } from './services/storage';
import { DesktopStore } from './services/store';
import {
  clearNativeIdleGrace,
  getAppVersion,
  listenTauriEvent,
  updateNativeShortcuts,
} from './shared/config';
import { SyncEngine } from './sync/syncEngine';
import './styles/app.css';
import { ComplianceView } from './views/ComplianceView';
import { CrmView } from './views/CrmView';
import { DashboardView } from './views/DashboardView';
import { IdlePromptDialog } from './views/Dialogs';
import { EntriesView } from './views/EntriesView';
import { ExpensesView } from './views/ExpensesView';
import { FinanceExtraView } from './views/FinanceExtraView';
import { InvoicesView } from './views/InvoicesView';
import { KanbanView } from './views/KanbanView';
import { ProjectsView } from './views/ProjectsView';
import { ReportsView } from './views/ReportsView';
import { SettingsView } from './views/SettingsView';
import { Shell, type NavTab } from './views/Shell';
import { WorkdayCard } from './views/WorkdayCard';
import { WorkforceView } from './views/WorkforceView';

export function DesktopApp() {
  const store = useMemo(() => new DesktopStore(), []);
  const [snap, setSnap] = useState(() => store.getState());
  const [tab, setTab] = useState<NavTab>('dashboard');
  const clientRef = useRef<DesktopApiClient | null>(null);

  const syncEngine = useMemo(() => new SyncEngine(store, () => clientRef.current), [store]);

  useEffect(() => {
    const unsub = store.subscribe(() => setSnap(store.getState()));
    const unlisteners: Array<() => void> = [];

    void listenTauriEvent<string>('tray:action', (action) => {
      const client = clientRef.current;
      if (!client) return;
      if (action === 'pause-timer') {
        void client.pauseTimer().then(() => syncEngine.syncOnce()).catch(() => undefined);
      } else if (action === 'resume-timer') {
        void client.resumeTimer().then(() => syncEngine.syncOnce()).catch(() => undefined);
      } else if (action === 'stop-timer') {
        void stopTimerWithReconcile(client).then(() => syncEngine.syncOnce()).catch(() => undefined);
      } else if (action === 'start-timer') {
        const firstProject = store.getState().projects[0];
        if (firstProject) {
          void startTimerWithReconcile(client, { projectId: firstProject.id })
            .then(() => syncEngine.syncOnce())
            .catch(() => undefined);
        } else {
          setTab('dashboard');
        }
      }
    }).then((fn) => unlisteners.push(fn));

    void listenTauriEvent<void>('shortcut:toggle-timer', () => {
      const client = clientRef.current;
      if (!client) return;
      const cur = store.getState();
      if (cur.timerActive) {
        void stopTimerWithReconcile(client).then(() => syncEngine.syncOnce()).catch(() => undefined);
      } else if (cur.projects[0]) {
        void startTimerWithReconcile(client, { projectId: cur.projects[0].id })
          .then(() => syncEngine.syncOnce())
          .catch(() => undefined);
      }
    }).then((fn) => unlisteners.push(fn));

    void (async () => {
      const [appVersion, serverUrl, apiToken, tokenServerUrl, username, locale, theme] = await Promise.all([
        getAppVersion(),
        storage.get('server_url'),
        storage.get('api_token'),
        storage.get('api_token_server_url'),
        storage.get('username'),
        storage.get('locale'),
        storage.get('theme_mode'),
      ]);
      const safeLocale: Locale = locale === 'de' ? 'de' : 'en';
      const safeTheme: 'system' | 'light' | 'dark' =
        theme === 'light' || theme === 'dark' ? theme : 'system';
      if (safeTheme === 'system') document.documentElement.removeAttribute('data-theme');
      else document.documentElement.setAttribute('data-theme', safeTheme);

      const tokenMatchesServer = !tokenServerUrl || !serverUrl || tokenServerUrl === serverUrl;
      const activeToken = tokenMatchesServer ? apiToken : null;

      store.update({
        appVersion,
        serverUrl: serverUrl ?? '',
        apiToken: activeToken,
        username,
        locale: safeLocale,
        theme: safeTheme,
      });

      if (serverUrl && activeToken) {
        clientRef.current = new DesktopApiClient(serverUrl, activeToken);
        void DesktopApiClient.checkServerInfo(serverUrl).then((info) => {
          if (info.ok && info.version) store.update({ serverVersion: info.version });
        });
        syncEngine.start(30_000);
      } else {
        setTab('settings');
      }
    })();
    return () => {
      unsub();
      for (const off of unlisteners) off();
      syncEngine.stop();
    };
  }, [store, syncEngine]);

  const applyConnection = async (serverUrl: string, token: string, username?: string, serverVersion?: string) => {
    clientRef.current = new DesktopApiClient(serverUrl, token);
    await Promise.all([
      storage.set('server_url', serverUrl),
      storage.set('api_token', token),
      storage.set('api_token_server_url', serverUrl),
      username ? storage.set('username', username) : Promise.resolve(),
    ]);
    store.update({
      serverUrl,
      serverVersion: serverVersion ?? store.getState().serverVersion,
      apiToken: token,
      username: username ?? store.getState().username,
      connectionState: CONNECTION_STATE.CONNECTED,
      connectionError: null,
    });
    recordDiagnostic('info', 'auth', `Connected to ${serverUrl}`);
    syncEngine.start(30_000);
    await syncEngine.syncOnce();
    setTab('dashboard');
  };

  return (
    <Shell state={snap} locale={snap.locale} activeTab={tab} onSelectTab={setTab}>
      {tab === 'dashboard' ? (
        <div className="twb-stack">
          <WorkdayCard active={snap.timerActive} paused={snap.timerPaused} />
          <DashboardView
            state={snap}
            locale={snap.locale}
            actions={{
              async onStart(projectId, notes) {
                if (!clientRef.current) return;
                await startTimerWithReconcile(clientRef.current, { projectId, notes });
                await syncEngine.syncOnce();
              },
              async onPause() {
                if (!clientRef.current) return;
                await clientRef.current.pauseTimer();
                await syncEngine.syncOnce();
              },
              async onResume() {
                if (!clientRef.current) return;
                await clientRef.current.resumeTimer();
                await syncEngine.syncOnce();
              },
              async onStop() {
                if (!clientRef.current) return;
                await stopTimerWithReconcile(clientRef.current);
                await syncEngine.syncOnce();
              },
            }}
          />
        </div>
      ) : null}
      {tab === 'entries' ? <EntriesView entries={snap.entries} /> : null}
      {tab === 'projects' ? <ProjectsView projects={snap.projects} /> : null}
      {tab === 'expenses' ? <ExpensesView expenses={snap.expenses} /> : null}
      {tab === 'invoices' ? <InvoicesView invoices={snap.invoices} /> : null}
      {tab === 'reports' ? <ReportsView entries={snap.entries} /> : null}
      {tab === 'workforce' ? <WorkforceView serverUrl={snap.serverUrl} /> : null}
      {tab === 'kanban' ? <KanbanView serverUrl={snap.serverUrl} /> : null}
      {tab === 'crm' ? <CrmView serverUrl={snap.serverUrl} /> : null}
      {tab === 'finance' ? <FinanceExtraView serverUrl={snap.serverUrl} /> : null}
      {tab === 'compliance' ? <ComplianceView entries={getDiagnostics()} /> : null}
      {tab === 'settings' ? (
        <SettingsView
          state={snap}
          locale={snap.locale}
          actions={{
            async onConnectPassword(rawUrl, username, password) {
              const valid = validateServerUrl(rawUrl);
              if (!valid.ok || !valid.url) return { error: valid.message ?? 'Invalid URL.' };
              const info = await DesktopApiClient.checkServerInfo(valid.url);
              if (!info.ok) return { error: info.message ?? 'Server check failed.' };
              const login = await DesktopApiClient.login(valid.url, username.trim(), password);
              if (login.requires2fa && login.tempToken) {
                return { requires2fa: true, tempToken: login.tempToken };
              }
              if (!login.ok || !login.token) return { error: login.message ?? 'Sign-in failed.' };
              await applyConnection(valid.url, login.token, username.trim(), info.version);
              return {};
            },
            async onVerify2fa(rawUrl, tempToken, code) {
              const valid = validateServerUrl(rawUrl);
              if (!valid.ok || !valid.url) return valid.message ?? 'Invalid URL.';
              const info = await DesktopApiClient.checkServerInfo(valid.url);
              const result = await DesktopApiClient.verify2fa(valid.url, tempToken, code);
              if (!result.ok || !result.token) return result.message ?? 'Verification failed.';
              await applyConnection(valid.url, result.token, undefined, info.version);
              return null;
            },
            async onConnectToken(rawUrl, token) {
              const valid = validateServerUrl(rawUrl);
              if (!valid.ok || !valid.url) return valid.message ?? 'Invalid URL.';
              const trimmed = token.trim();
              if (!trimmed.startsWith('tt_')) return 'API token must start with tt_.';
              const info = await DesktopApiClient.checkServerInfo(valid.url);
              if (!info.ok) return info.message ?? 'Server check failed.';
              const probe = new DesktopApiClient(valid.url, trimmed);
              try {
                await probe.getTimerStatus();
              } catch (error) {
                return error instanceof Error ? error.message : 'Token validation failed.';
              }
              await applyConnection(valid.url, trimmed, undefined, info.version);
              return null;
            },
            async onDisconnect() {
              syncEngine.stop();
              clientRef.current = null;
              await Promise.all([
                storage.remove('api_token'),
                storage.remove('api_token_server_url'),
                storage.remove('username'),
                clearNativeIdleGrace(),
              ]);
              store.update({
                apiToken: null,
                serverVersion: null,
                username: null,
                connectionState: CONNECTION_STATE.NOT_CONFIGURED,
                connectionError: null,
                timerActive: false,
                timerPaused: false,
                timer: null,
                idlePromptToken: null,
                needsReview: false,
                projects: [],
                tasks: [],
                entries: [],
                expenses: [],
                invoices: [],
                lastSyncAt: null,
              });
            },
            onLocaleChange(locale) {
              store.update({ locale });
              void storage.set('locale', locale);
            },
            onThemeChange(theme) {
              store.update({ theme });
              if (theme === 'system') document.documentElement.removeAttribute('data-theme');
              else document.documentElement.setAttribute('data-theme', theme);
              void storage.set('theme_mode', theme);
            },
            async onUpdateShortcuts(toggleTimer, showWindow) {
              const payload = { toggle_timer: toggleTimer.trim(), show_window: showWindow.trim() };
              await storage.set('global_shortcuts', JSON.stringify(payload));
              await updateNativeShortcuts(payload);
              return null;
            },
          }}
        />
      ) : null}

      <IdlePromptDialog
        open={Boolean(snap.idlePromptToken)}
        locale={snap.locale}
        onKeep={() => {
          const client = clientRef.current;
          const token = snap.idlePromptToken;
          if (!client) return;
          void client.idleResponse('yes', token).then(() => clearNativeIdleGrace()).then(() => syncEngine.syncOnce());
        }}
        onStop={() => {
          const client = clientRef.current;
          const token = snap.idlePromptToken;
          if (!client) return;
          void client.idleResponse('stop', token).then(() => clearNativeIdleGrace()).then(() => syncEngine.syncOnce());
        }}
      />
    </Shell>
  );
}

const rootEl = document.getElementById('root');
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <DesktopApp />
    </StrictMode>,
  );
}
