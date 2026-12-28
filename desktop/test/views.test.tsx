// @vitest-environment jsdom
import { render, fireEvent } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { createInitialSnapshot } from '../src/services/store';
import { ComplianceView } from '../src/views/ComplianceView';
import { CrmView } from '../src/views/CrmView';
import { DashboardView } from '../src/views/DashboardView';
import { IdlePromptDialog } from '../src/views/Dialogs';
import { EntriesView } from '../src/views/EntriesView';
import { ExpensesView } from '../src/views/ExpensesView';
import { FinanceExtraView } from '../src/views/FinanceExtraView';
import { InvoicesView } from '../src/views/InvoicesView';
import { KanbanView } from '../src/views/KanbanView';
import { ProjectsView } from '../src/views/ProjectsView';
import { ReportsView } from '../src/views/ReportsView';
import { SettingsView } from '../src/views/SettingsView';
import { Shell } from '../src/views/Shell';
import { WorkdayCard } from '../src/views/WorkdayCard';
import { WorkforceView } from '../src/views/WorkforceView';

describe('desktop React views', () => {
  it('renders dashboard, idle prompt dialog, and all navigation views cleanly', () => {
    const snap = createInitialSnapshot();
    snap.projects = [{ id: 1, name: 'Acme', status: 'active' }];
    snap.entries = [{ id: 2, project_name: 'Acme', duration_formatted: '01:00', duration_seconds: 3600 }];
    snap.expenses = [{ id: 3, title: 'Miles', amount: '25.00', currency: 'USD' }];
    snap.invoices = [{ id: 4, invoice_number: 'INV-1', status: 'paid', total_amount: '100.00', currency: 'USD' }];

    const onKeep = vi.fn();
    const onStop = vi.fn();
    const modal = render(<IdlePromptDialog open locale="en" onKeep={onKeep} onStop={onStop} />);
    fireEvent.click(modal.getByText('Yes, keep working'));
    fireEvent.click(modal.getByText('No, stop timer'));
    expect(onKeep).toHaveBeenCalledTimes(1);
    expect(onStop).toHaveBeenCalledTimes(1);

    const noop = async () => undefined;
    const shell = render(
      <Shell state={snap} locale="en" activeTab="dashboard" onSelectTab={() => undefined}>
        <WorkdayCard active paused={false} />
        <DashboardView state={snap} locale="en" actions={{ onStart: noop, onPause: noop, onResume: noop, onStop: noop }} />
        <EntriesView entries={snap.entries} />
        <ProjectsView projects={snap.projects} />
        <ExpensesView expenses={snap.expenses} />
        <InvoicesView invoices={snap.invoices} />
        <ReportsView entries={snap.entries} />
        <WorkforceView serverUrl="http://127.0.0.1:8088" />
        <ComplianceView entries={[]} />
        <CrmView serverUrl="http://127.0.0.1:8088" />
        <KanbanView serverUrl="http://127.0.0.1:8088" />
        <FinanceExtraView serverUrl="http://127.0.0.1:8088" />
        <SettingsView
          state={snap}
          locale="en"
          actions={{
            onConnectPassword: async () => ({}),
            onVerify2fa: async () => null,
            onConnectToken: async () => null,
            onDisconnect: noop,
            onLocaleChange: () => undefined,
            onThemeChange: () => undefined,
            onUpdateShortcuts: async () => null,
          }}
        />
      </Shell>,
    );
    expect(shell.container.textContent).toContain('Time Will Bill');
    expect(shell.container.textContent).toContain(`v${snap.appVersion}`);
    expect(shell.container.textContent).toContain('Desktop v');
    expect(shell.container.textContent).toContain('INV-1');
    expect(shell.container.textContent).toContain('Acme');
  });
});
