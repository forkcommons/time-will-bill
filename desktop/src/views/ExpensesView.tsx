import { Card, EmptyState } from '../components/ui';
import type { ExpenseSummary } from '../services/api';
import { formatMoney } from '../utils/format';
import { nonEmpty } from '../utils/helpers';

export function ExpensesView({ expenses }: { expenses: readonly ExpenseSummary[] }) {
  return (
    <Card title="Expenses">
      {expenses.length === 0 ? (
        <EmptyState text="No expenses synced yet." />
      ) : (
        <table className="twb-table">
          <thead>
            <tr>
              <th>Date</th>
              <th>Description</th>
              <th>Category</th>
              <th>Amount</th>
            </tr>
          </thead>
          <tbody>
            {expenses.map((exp) => (
              <tr key={exp.id}>
                <td>{nonEmpty(exp.expense_date)}</td>
                <td>{nonEmpty(exp.title)}</td>
                <td>{nonEmpty(exp.category)}</td>
                <td className="twb-num">{formatMoney(exp.amount, exp.currency_code ?? exp.currency ?? 'USD')}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}
