import { useEffect, useState } from 'react';
import { Badge, Button, Card } from '../components/ui';
import { t, type Locale } from '../i18n/i18n';
import type { DesktopSnapshot } from '../services/store';
import { elapsedSeconds, formatElapsedClock } from '../utils/format';

export interface DashboardActions {
  onStart(projectId: number, notes: string): Promise<void>;
  onPause(): Promise<void>;
  onResume(): Promise<void>;
  onStop(): Promise<void>;
}

export function DashboardView({
  state,
  locale,
  actions,
}: {
  state: DesktopSnapshot;
  locale: Locale;
  actions: DashboardActions;
}) {
  const [projectId, setProjectId] = useState<string>('');
  const [notes, setNotes] = useState('');
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (!state.timerActive || state.timerPaused) return;
    const handle = setInterval(() => setNowMs(Date.now()), 1000);
    return () => clearInterval(handle);
  }, [state.timerActive, state.timerPaused]);

  const elapsed = formatElapsedClock(elapsedSeconds(state.timer, nowMs));

  const run = async (fn: () => Promise<void>) => {
    setBusy(true);
    try {
      await fn();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="twb-stack">
      <Card title={t(locale, 'navDashboard')}>
        {state.needsReview ? <Badge tone="warn">{t(locale, 'needsReview')}</Badge> : null}
        {state.timerActive && state.timer ? (
          <div className="twb-timer-box">
            <div className={`twb-clock ${state.timerPaused ? 'is-paused' : ''}`}>{elapsed}</div>
            <div className="twb-muted">
              <strong>{state.timer.project_name ?? 'Timer'}</strong>
              {state.timer.task_name ? ` · ${state.timer.task_name}` : ''}
              {state.timerPaused ? ' (Paused)' : ''}
            </div>
            <div className="twb-row twb-center">
              {state.timerPaused ? (
                <Button variant="primary" disabled={busy} onClick={() => void run(actions.onResume)}>
                  {t(locale, 'resumeTimer')}
                </Button>
              ) : (
                <Button variant="secondary" disabled={busy} onClick={() => void run(actions.onPause)}>
                  {t(locale, 'pauseTimer')}
                </Button>
              )}
              <Button variant="danger" disabled={busy} onClick={() => void run(actions.onStop)}>
                {t(locale, 'stopTimer')}
              </Button>
            </div>
          </div>
        ) : (
          <div className="twb-stack">
            <label className="twb-field">
              <span>{t(locale, 'navProjects')}</span>
              <select value={projectId} onChange={(e) => setProjectId(e.target.value)}>
                <option value="">Select a project...</option>
                {state.projects.map((p) => (
                  <option key={p.id} value={String(p.id)}>
                    {p.code ? `${p.name} (${p.code})` : p.name}
                  </option>
                ))}
              </select>
            </label>
            <label className="twb-field">
              <span>Notes</span>
              <input
                type="text"
                value={notes}
                onChange={(e) => setNotes(e.target.value)}
                placeholder="What are you working on?"
              />
            </label>
            <Button
              variant="primary"
              disabled={busy || !projectId}
              onClick={() =>
                void run(async () => {
                  await actions.onStart(Number(projectId), notes);
                  setNotes('');
                })
              }
            >
              {t(locale, 'startTimer')}
            </Button>
          </div>
        )}
      </Card>
    </div>
  );
}
