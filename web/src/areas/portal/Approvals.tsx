import { useQuery } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import { api, Badge, Card, Data, DateText, ErrorBox, Hours, Loading, Num, PageHead, Stack, Tabs, t } from "../../kit";
import { PortalNav, approvalLabel, approvalTone, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { ApprovalsReply } from "./types/index.ts";

const FILTERS = ["pending", "approved", "rejected", "all"] as const;

function filterLabel(id: string): string {
  if (id === "approved") return t("Approved");
  if (id === "rejected") return t("Rejected");
  if (id === "all") return t("All");
  return t("Pending");
}

export default function PortalApprovals() {
  const [params, setParams] = useSearchParams();
  const status = FILTERS.find((f) => f === params.get("status")) ?? "pending";
  const query = useQuery({
    queryKey: ["portal", "approvals", status],
    queryFn: () => api.get<ApprovalsReply>(`${portalApi}/approvals`, { status }),
  });
  useLive("client_approval.", () => void query.refetch());
  const data = query.data;
  const change = (next: string) => setParams(next === "pending" ? {} : { status: next }, { replace: true });
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Approvals")}
        sub={t("Hours your team asked you to approve")}
        back={{ to: "/client-portal", label: t("Dashboard") }}
        actions={data ? <Badge tone={data.pending_count ? "warn" : "neutral"}>{t("{count} waiting", { count: data.pending_count })}</Badge> : undefined}
      />
      <Tabs label={t("Filter approvals")} value={status} onChange={change} tabs={FILTERS.map((id) => ({ id, label: filterLabel(id) }))} />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && data.approvals.length === 0 && (
        <Card><p className="muted">{status === "pending" ? t("No approvals are waiting for you.") : t("No approvals found.")}</p></Card>
      )}
      {data && data.approvals.length > 0 && (
        <Card>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Project")}</th>
                  <th scope="col">{t("Task")}</th>
                  <th scope="col" className="end">{t("Duration")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col" className="end">{t("Time Entry")}</th>
                  <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                </tr>
              </thead>
              <tbody>
                {data.approvals.map((approval) => (
                  <tr key={approval.id}>
                    <td data-label={t("Date")}><DateText value={approval.entry?.work_date ?? approval.requested_at} /></td>
                    <td data-label={t("Project")}><Data>{approval.project_name ?? "—"}</Data></td>
                    <td data-label={t("Task")}><Data>{approval.entry?.task_name ?? "—"}</Data></td>
                    <td data-label={t("Duration")} className="end"><Hours hours={approval.entry?.duration_hours ?? 0} /></td>
                    <td data-label={t("Status")}><Badge tone={approvalTone(approval.status)}>{approvalLabel(approval.status)}</Badge></td>
                    <td data-label={t("Time Entry")} className="end"><Num value={approval.time_entry_id} /></td>
                    <td data-label={t("Actions")}>
                      <Link to={`/client-portal/approvals/${approval.id}`} className="btn small">{t("View")}</Link>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </Stack>
  );
}
