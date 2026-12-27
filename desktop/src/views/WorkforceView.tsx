import { Card } from '../components/ui';

export function WorkforceView({ serverUrl }: { serverUrl: string }) {
  return (
    <Card title="Team & planning">
      <p className="twb-muted">
        Team schedules, leave balances, and capacity heatmaps live on your Time Will Bill server
        {serverUrl ? ` (${serverUrl}/planning)` : ''}.
      </p>
    </Card>
  );
}
