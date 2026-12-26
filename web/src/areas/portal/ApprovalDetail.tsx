import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Badge, Card, Data, DateText, ErrorBox, Facts, Form, Hours, Loading, PageHead, Stack, t, useToast, type Values,
} from "../../kit";
import { PortalNav, approvalLabel, approvalTone, portalApi } from "./parts.tsx";
import type { ApprovalReply, ApprovalView } from "./types/index.ts";

export default function PortalApprovalDetail() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["portal", "approvals", "one", id],
    queryFn: () => api.get<ApprovalView>(`${portalApi}/approvals/${encodeURIComponent(id)}`),
  });
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["portal", "approvals"] });
    await query.refetch();
  };
  const approve = async (values: Values) => {
    const reply = await api.post<ApprovalReply>(`${portalApi}/approvals/${encodeURIComponent(id)}/approve`, { comment: values.comment || null });
    await refresh();
    toast(reply.message ?? t("Time entry approved successfully."));
  };
  const reject = async (values: Values) => {
    const reply = await api.post<ApprovalReply>(`${portalApi}/approvals/${encodeURIComponent(id)}/reject`, { reason: values.reason });
    await refresh();
    toast(reply.message ?? t("Time entry rejected."));
  };
  if (query.isError) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) {
    return (
      <Stack gap="large">
        <PortalNav />
        <PageHead title={t("Approval Details")} back={{ to: "/client-portal/approvals", label: t("Approvals") }} />
        <Loading />
      </Stack>
    );
  }
  const approval = query.data;
  const entry = approval.entry;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Approval Details")}
        sub={t("Time Entry") + " #" + String(approval.time_entry_id)}
        back={{ to: "/client-portal/approvals", label: t("Approvals") }}
      />
      <Card title={t("Time Entry")}>
        <Stack>
          <Facts
            items={[
              [t("Status"), <Badge key="s" tone={approvalTone(approval.status)}>{approvalLabel(approval.status)}</Badge>],
              [t("Time Entry"), <Data key="t">{"#" + String(approval.time_entry_id)}</Data>],
              [t("Project"), <Data key="p">{approval.project_name ?? (entry?.project_name ?? "—")}</Data>],
              [t("Task"), <Data key="k">{entry?.task_name ?? t("No Task")}</Data>],
              [t("Date"), <DateText key="d" value={entry?.work_date ?? null} />],
              [t("Duration"), <Hours key="h" hours={entry?.duration_hours ?? 0} />],
              [t("Start Time"), <DateText key="st" value={entry?.start_time ?? null} />],
              [t("End Time"), <DateText key="en" value={entry?.end_time ?? null} />],
              [t("Billable"), entry?.billable ? t("Yes") : t("No")],
              [t("Requested on"), <DateText key="r" value={approval.requested_at} />],
              [t("Requested by"), <Data key="by">{approval.requester_name ?? "—"}</Data>],
            ]}
          />
          {entry?.notes && (
            <div>
              <h3>{t("Notes")}</h3>
              <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{entry.notes}</p>
            </div>
          )}
          {entry?.tags && <p className="muted"><Data>{entry.tags}</Data></p>}
          {approval.request_comment && (
            <div>
              <h3>{t("Request Comment")}</h3>
              <p data-raw="">{approval.request_comment}</p>
            </div>
          )}
          {approval.status === "approved" && (
            <div>
              <h3>{t("Approval Comment")}</h3>
              <p data-raw="">{approval.approval_comment ?? "—"}</p>
              <p className="muted">{t("Approved on")} <DateText value={approval.approved_at} /></p>
            </div>
          )}
          {approval.status === "rejected" && (
            <div>
              <h3>{t("Rejection Reason")}</h3>
              <p data-raw="">{approval.rejection_reason ?? "—"}</p>
              <p className="muted">{t("Rejected on")} <DateText value={approval.rejected_at} /></p>
            </div>
          )}
        </Stack>
      </Card>
      {approval.status === "pending" && (
        <Card title={t("Actions")}>
          <Stack gap="large">
            <Form
              fields={[{ name: "comment", label: t("Comment (optional)"), type: "textarea", placeholder: t("Add a comment...") }]}
              submitLabel={t("Approve Time Entry")}
              onSubmit={approve}
            />
            <Form
              fields={[{ name: "reason", label: t("Rejection Reason"), type: "textarea", required: true, placeholder: t("Please provide a reason for rejecting this time entry...") }]}
              submitLabel={t("Reject Time Entry")}
              onSubmit={reject}
            />
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
