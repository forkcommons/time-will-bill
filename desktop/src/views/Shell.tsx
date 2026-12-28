import type { ReactNode } from 'react';
import { Badge } from '../components/ui';
import { CONNECTION_STATE } from '../connection/connection_state';
import { t, type Locale } from '../i18n/i18n';
import type { DesktopSnapshot } from '../services/store';

export type NavTab =
  | 'dashboard'
  | 'entries'
  | 'projects'
  | 'expenses'
  | 'invoices'
  | 'reports'
  | 'workforce'
  | 'compliance'
  | 'crm'
  | 'kanban'
  | 'finance'
  | 'settings';

const NAV_ITEMS: Array<{ id: NavTab; labelKey: Parameters<typeof t>[1] }> = [
  { id: 'dashboard', labelKey: 'navDashboard' },
  { id: 'entries', labelKey: 'navEntries' },
  { id: 'projects', labelKey: 'navProjects' },
  { id: 'expenses', labelKey: 'navExpenses' },
  { id: 'invoices', labelKey: 'navInvoices' },
  { id: 'reports', labelKey: 'navReports' },
  { id: 'workforce', labelKey: 'navWorkforce' },
  { id: 'kanban', labelKey: 'navKanban' },
  { id: 'crm', labelKey: 'navCrm' },
  { id: 'finance', labelKey: 'navFinance' },
  { id: 'compliance', labelKey: 'navCompliance' },
  { id: 'settings', labelKey: 'navSettings' },
];

export function Shell({
  state,
  locale,
  activeTab,
  onSelectTab,
  children,
}: {
  state: DesktopSnapshot;
  locale: Locale;
  activeTab: NavTab;
  onSelectTab(tab: NavTab): void;
  children: ReactNode;
}) {
  const tone =
    state.connectionState === CONNECTION_STATE.CONNECTED
      ? 'ok'
      : state.connectionState === CONNECTION_STATE.OFFLINE
        ? 'warn'
        : 'neutral';
  const statusLabel =
    state.connectionState === CONNECTION_STATE.CONNECTED
      ? t(locale, 'statusConnected')
      : state.connectionState === CONNECTION_STATE.OFFLINE
        ? t(locale, 'statusOffline')
        : t(locale, 'statusDisconnected');

  return (
    <div className="twb-shell">
      <aside className="twb-sidebar">
        <div className="twb-brand">Time Will Bill</div>
        <Badge tone={tone}>{statusLabel}</Badge>
        <nav className="twb-nav" aria-label="Primary">
          {NAV_ITEMS.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`twb-nav-btn ${activeTab === item.id ? 'is-active' : ''}`}
              onClick={() => onSelectTab(item.id)}
            >
              {t(locale, item.labelKey)}
            </button>
          ))}
        </nav>
        <div className="twb-version">{`v${state.appVersion}`}</div>
      </aside>
      <main className="twb-main">{children}</main>
    </div>
  );
}
