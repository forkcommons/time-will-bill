import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Card,
  DataTable,
  DateText,
  ErrorBox,
  Grid,
  LinkButton,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
  useCan,
  useLive,
} from "../../kit";
import { issuesApi, priorities, PriorityBadge, StatusBadge, statuses } from "./parts.tsx";
import type { Issue, IssueListReply, IssueOptions, IssueStats } from "./types/index.ts";

export default function IssueList() {
  const can = useCan();
  const client = useQueryClient();
  const options = useQuery({
    queryKey: ["issues", "options"],
    queryFn: () => api.get<IssueOptions>(`${issuesApi}/options`),
  });
  const stats = useQuery({
    queryKey: ["issues", "stats"],
    queryFn: () => api.get<IssueStats>(`${issuesApi}/stats`),
  });
  useLive("issue.", () => {
    void client.invalidateQueries({ queryKey: ["issues"] });
  });
  const canCreate = can("create_issues");
  const clients = (options.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name }));
  const projects = (options.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name }));
  const users = (options.data?.users ?? []).map((u) => ({ value: String(u.id), label: u.display_name }));
  const createButton = canCreate ? (
    <LinkButton to="/issues/new" variant="primary">
      {t("Create Issue")}
    </LinkButton>
  ) : null;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Issues")}
        sub={t("Manage client-reported issues and bugs")}
        actions={createButton}
      />
      <ErrorBox error={stats.error} retry={() => void stats.refetch()} />
      {stats.data && (
        <Grid min={10}>
          <StatTile label={t("Total Issues")} value={<Num value={stats.data.total_issues} />} />
          <StatTile tone="info" label={t("Open Issues")} value={<Num value={stats.data.open_issues} />} />
          <StatTile tone="good" label={t("Resolved")} value={<Num value={stats.data.resolved_issues} />} />
          <StatTile label={t("Closed")} value={<Num value={stats.data.closed_issues} />} />
        </Grid>
      )}
      <Card>
        <DataTable<Issue>
          id="issues"
          load={(params) => api.get<IssueListReply>(`${issuesApi}/manage`, params)}
          rowLink={(issue) => `/issues/${issue.id}`}
          filters={[
            { name: "status", label: t("Status"), options: statuses() },
            { name: "priority", label: t("Priority"), options: priorities() },
            { name: "client_id", label: t("Client"), options: clients },
            { name: "project_id", label: t("Project"), options: projects },
            { name: "assigned_to", label: t("Assigned To"), options: users },
          ]}
          columns={[
            { id: "title", label: t("Title"), sort: true, render: (issue) => issue.title },
            { id: "client_name", label: t("Client"), render: (issue) => issue.client_name ?? "—" },
            { id: "project_name", label: t("Project"), render: (issue) => issue.project_name ?? "—" },
            { id: "status", label: t("Status"), sort: true, render: (issue) => <StatusBadge status={issue.status} /> },
            { id: "priority", label: t("Priority"), sort: true, render: (issue) => <PriorityBadge priority={issue.priority} /> },
            { id: "assigned_user", label: t("Assigned To"), render: (issue) => issue.assigned_user ?? "—" },
            { id: "created_at", label: t("Created"), sort: true, render: (issue) => <DateText value={issue.created_at} /> },
          ]}
          empty={{
            title: t("No issues found"),
            text: t("No issues match your filters. Create an issue or adjust your filters."),
            action: createButton,
          }}
        />
      </Card>
    </Stack>
  );
}
