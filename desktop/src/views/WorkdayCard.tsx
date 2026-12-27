import { Badge, Card } from '../components/ui';

export function WorkdayCard({ active, paused }: { active: boolean; paused: boolean }) {
  const label = !active ? 'Off clock' : paused ? 'On break' : 'Working';
  const tone = !active ? 'neutral' : paused ? 'warn' : 'ok';
  return (
    <Card title="Workday status">
      <Badge tone={tone}>{label}</Badge>
    </Card>
  );
}
