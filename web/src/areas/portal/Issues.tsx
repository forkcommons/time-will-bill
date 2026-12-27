import { useQuery } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import { api, Badge, Card, Data, DateText, ErrorBox, LinkButton, Loading, PageHead, Stack, Tabs, t } from "../../kit";
import { PortalNav, issueStatusLabel, issueStatusTone, portalApi, priorityLabel, priorityTone, usePortalLive as useLive } from "./parts.tsx";
import type { IssuesReply } from "./types/index.ts";

const FILTERS = ["all", "open", "in_progress", "resolved", "closed"] as const;

function filterLabel(id: string): string {
  if (id === "all") return t("All");
  return issueStatusLabel(id);
}

export default function PortalIssues() {
  const [params, setParams] = useSearchParams();
  const status = FILTERS.find((f) => f === params.get("status")) ?? "all";
  const query = useQuery({
    queryKey: ["portal", "issues", status],
    queryFn: () => api.get<IssuesReply>(`${portalApi}/issues`, { status }),
  });
  useLive("issue.", () => void query.refetch());
  const data = query.data;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Issue Reports")}
        sub={t("Report and track issues for your projects")}
        back={{ to: "/client-portal", label: t("Dashboard") }}
        actions={data?.portal_issues_enabled ? <LinkButton to="/client-portal/issues/new" variant="primary">{t("Report New Issue")}</LinkButton> : undefined}
      />
      <Tabs
        label={t("Filter issues")}
        value={status}
        onChange={(next) => setParams(next === "all" ? {} : { status: next }, { replace: true })}
        tabs={FILTERS.map((id) => ({ id, label: filterLabel(id) }))}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && data.issues.length === 0 && <Card><p className="muted">{t("No issues found.")}</p></Card>}
      {data && data.issues.length > 0 && (
        <Stack gap="small">
          {data.issues.map((issue) => (
            <Card key={issue.id}>
              <Stack gap="small">
                <Link to={`/client-portal/issues/${issue.id}`}><strong data-raw="">{issue.title}</strong></Link>
                <div className="row">
                  <Badge tone={issueStatusTone(issue.status)}>{issueStatusLabel(issue.status)}</Badge>
                  <Badge tone={priorityTone(issue.priority)}>{priorityLabel(issue.priority)}</Badge>
                  {issue.project_name && <Data>{issue.project_name}</Data>}
                  <span className="muted"><DateText value={issue.created_at} /></span>
                </div>
                {issue.description && <p className="muted" data-raw="">{issue.description}</p>}
              </Stack>
            </Card>
          ))}
        </Stack>
      )}
    </Stack>
  );
}
