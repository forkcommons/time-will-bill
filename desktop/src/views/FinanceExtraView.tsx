import { Card } from '../components/ui';

export function FinanceExtraView({ serverUrl }: { serverUrl: string }) {
  return (
    <Card title="Finance & billing">
      <p className="twb-muted">
        Credit notes, retainers, recurring invoices, and payment links are managed on the server
        {serverUrl ? ` (${serverUrl}/invoices)` : ''}.
      </p>
    </Card>
  );
}
