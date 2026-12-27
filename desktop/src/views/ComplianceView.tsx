import { Card, EmptyState } from '../components/ui';
import type { DiagnosticEntry } from '../services/diagnostics';

export function ComplianceView({ entries }: { entries: readonly DiagnosticEntry[] }) {
  return (
    <Card title="Local diagnostics & privacy log">
      <p className="twb-muted">Telemetry is disabled. All logs stay on this computer.</p>
      {entries.length === 0 ? (
        <EmptyState text="No diagnostic events recorded." />
      ) : (
        <ul className="twb-list">
          {entries.map((entry, idx) => (
            <li key={`${entry.at}-${idx}`}>
              <span className="twb-muted">{entry.at}</span> [{entry.level}] {entry.area}: {entry.message}
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
