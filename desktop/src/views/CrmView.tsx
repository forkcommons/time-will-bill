import { Card } from '../components/ui';

export function CrmView({ serverUrl }: { serverUrl: string }) {
  return (
    <Card title="Clients & CRM">
      <p className="twb-muted">
        Manage contacts, deals, and client records in the web app
        {serverUrl ? ` (${serverUrl}/clients)` : ''}.
      </p>
    </Card>
  );
}
