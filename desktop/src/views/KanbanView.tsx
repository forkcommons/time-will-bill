import { Card } from '../components/ui';

export function KanbanView({ serverUrl }: { serverUrl: string }) {
  return (
    <Card title="Task board">
      <p className="twb-muted">
        Kanban boards and milestones sync with your Time Will Bill server
        {serverUrl ? ` (${serverUrl}/tasks)` : ''}.
      </p>
    </Card>
  );
}
