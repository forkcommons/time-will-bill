import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Badge, Card, Data, DateText, ErrorBox, Facts, Loading, PageHead, Stack, t } from "../../kit";
import { PortalNav, issueStatusLabel, issueStatusTone, portalApi, priorityLabel, priorityTone, usePortalLive as useLive } from "./parts.tsx";
import type { IssueReply } from "./types/index.ts";

export default function PortalIssueDetail() {
  const { id = "" } = useParams();
  const query = useQuery({
    queryKey: ["portal", "issues", "one", id],
    queryFn: () => api.get<IssueReply>(`${portalApi}/issues/${encodeURIComponent(id)}`),
  });
  useLive("issue.", () => void query.refetch());
  if (query.isError) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) {
    return (
      <Stack gap="large">
        <PortalNav />
        <PageHead title={t("Issue")} back={{ to: "/client-portal/issues", label: t("Issues") }} />
        <Loading />
      </Stack>
    );
  }
  const issue = query.data.issue;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={issue.title}
        raw
        sub={t("Issue") + " #" + String(issue.id)}
        back={{ to: "/client-portal/issues", label: t("Issues") }}
      />
      <Card title={t("Description")}>
        {issue.description ? <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{issue.description}</p> : <p className="muted">{t("No description provided.")}</p>}
      </Card>
      <Card title={t("Details")}>
        <Facts
          items={[
            [t("Status"), <Badge key="s" tone={issueStatusTone(issue.status)}>{issueStatusLabel(issue.status)}</Badge>],
            [t("Priority"), <Badge key="p" tone={priorityTone(issue.priority)}>{priorityLabel(issue.priority)}</Badge>],
            [t("Project"), <Data key="pr">{issue.project_name ?? "—"}</Data>],
            [t("Linked Task"), <Data key="t">{issue.task_name ?? "—"}</Data>],
            [t("Submitted by"), <Data key="b">{issue.client_submitter_name ?? "—"}</Data>],
            [t("Created"), <DateText key="c" value={issue.created_at} />],
            [t("Last Updated"), <DateText key="u" value={issue.updated_at} />],
            [t("Resolved"), <DateText key="r" value={issue.resolved_at} />],
          ]}
        />
      </Card>
    </Stack>
  );
}
