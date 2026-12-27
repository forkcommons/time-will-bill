import { Card } from '../components/ui';
import type { TimeEntrySummary } from '../services/api';

export function ReportsView({ entries }: { entries: readonly TimeEntrySummary[] }) {
  const totalSeconds = entries.reduce((sum, entry) => sum + Number(entry.duration_seconds ?? 0), 0);
  const totalHours = (totalSeconds / 3600).toFixed(2);
  return (
    <Card title="Summary report">
      <div className="twb-row">
        <div>
          <div className="twb-muted">Entries synced</div>
          <div className="twb-stat">{entries.length}</div>
        </div>
        <div>
          <div className="twb-muted">Total hours</div>
          <div className="twb-stat">{totalHours}h</div>
        </div>
      </div>
    </Card>
  );
}
