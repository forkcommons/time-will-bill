import { Card, EmptyState } from '../components/ui';
import type { TimeEntrySummary } from '../services/api';
import { nonEmpty } from '../utils/helpers';

export function EntriesView({ entries }: { entries: readonly TimeEntrySummary[] }) {
  return (
    <Card title="Recent time entries">
      {entries.length === 0 ? (
        <EmptyState text="No time entries yet." />
      ) : (
        <table className="twb-table">
          <thead>
            <tr>
              <th>Date</th>
              <th>Project</th>
              <th>Task</th>
              <th>Duration</th>
              <th>Notes</th>
            </tr>
          </thead>
          <tbody>
            {entries.map((entry) => (
              <tr key={entry.id}>
                <td>{nonEmpty(entry.work_date)}</td>
                <td>{nonEmpty(entry.project ?? entry.project_name)}</td>
                <td>{nonEmpty(entry.task ?? entry.task_name)}</td>
                <td className="twb-num">{nonEmpty(entry.duration_formatted)}</td>
                <td>{nonEmpty(entry.notes)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}
