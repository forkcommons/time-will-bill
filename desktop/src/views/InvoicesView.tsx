import { Badge, Card, EmptyState } from '../components/ui';
import type { InvoiceSummary } from '../services/api';
import { formatMoney } from '../utils/format';
import { nonEmpty } from '../utils/helpers';

export function InvoicesView({ invoices }: { invoices: readonly InvoiceSummary[] }) {
  return (
    <Card title="Invoices">
      {invoices.length === 0 ? (
        <EmptyState text="No invoices synced yet." />
      ) : (
        <table className="twb-table">
          <thead>
            <tr>
              <th>Number</th>
              <th>Client</th>
              <th>Status</th>
              <th>Total</th>
            </tr>
          </thead>
          <tbody>
            {invoices.map((inv) => (
              <tr key={inv.id}>
                <td>{nonEmpty(inv.invoice_number)}</td>
                <td>{nonEmpty(inv.client_name)}</td>
                <td>
                  <Badge tone={inv.status === 'paid' ? 'ok' : 'neutral'}>{nonEmpty(inv.status)}</Badge>
                </td>
                <td className="twb-num">{formatMoney(inv.total_amount, inv.currency_code ?? inv.currency ?? 'USD')}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}
