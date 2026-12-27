import { Badge, Card, EmptyState } from '../components/ui';
import type { ProjectSummary } from '../services/api';
import { nonEmpty } from '../utils/helpers';

export function ProjectsView({ projects }: { projects: readonly ProjectSummary[] }) {
  return (
    <Card title="Projects">
      {projects.length === 0 ? (
        <EmptyState text="No projects found." />
      ) : (
        <table className="twb-table">
          <thead>
            <tr>
              <th>Project</th>
              <th>Client</th>
              <th>Status</th>
            </tr>
          </thead>
          <tbody>
            {projects.map((p) => (
              <tr key={p.id}>
                <td>{p.code ? `${p.name} (${p.code})` : p.name}</td>
                <td>{nonEmpty(p.client ?? p.client_name)}</td>
                <td>
                  <Badge tone={p.status === 'active' ? 'ok' : 'neutral'}>{nonEmpty(p.status, 'active')}</Badge>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}
