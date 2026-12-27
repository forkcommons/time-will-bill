import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Facts,
  Grid,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useMe,
  useToast,
} from "../../kit";
import { ApprovalBadge, RejectDialog, approvalsApi, timeApprovalsApi } from "./parts.tsx";
import type { ApprovalView } from "./types/index.ts";

interface ApprovalsReply {
  approvals: ApprovalView[];
}

function EntryPlace({ approval }: { approval: ApprovalView }) {
  const entry = approval.time_entry;
  if (entry.project_name) return <Data>{entry.project_name}</Data>;
  if (entry.client_name) {
    return (
      <span>
        <Data>{entry.client_name}</Data> <span className="muted">({t("Direct")})</span>
      </span>
    );
  }
  return <span className="muted">{t("No Project")}</span>;
}

function ApprovalFacts({ approval }: { approval: ApprovalView }) {
  return (
    <Facts
      items={[
        [t("Requested by"), <Data>{approval.requester_username ?? "—"}</Data>],
        [t("Duration"), <Hours seconds={approval.time_entry.duration_seconds} />],
        [t("Project"), <EntryPlace approval={approval} />],
        [t("Date"), <DateText value={approval.time_entry.work_date} />],
      ]}
    />
  );
}

export default function ApprovalsListPage() {
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const [rejecting, setRejecting] = useState<ApprovalView | null>(null);
  const [selected, setSelected] = useState<number[]>([]);
  const pending = useQuery({
    queryKey: ["approvals", "pending"],
    queryFn: () => api.get<ApprovalsReply>(`${approvalsApi}/pending`),
  });
  const mine = useQuery({
    queryKey: ["approvals", "mine"],
    queryFn: () => api.get<ApprovalsReply>(`${approvalsApi}/mine`),
  });
  useLive("time_entry_approval.", () => {
    void pending.refetch();
    void mine.refetch();
  });

  const refresh = () => client.invalidateQueries({ queryKey: ["approvals"] });
  const approve = async (approval: ApprovalView) => {
    try {
      await api.post(`${timeApprovalsApi}/${approval.id}/approve`, {});
      await refresh();
      toast(t("Time entry approved"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const reject = async (reason: string) => {
    if (!rejecting) return;
    await api.post(`${timeApprovalsApi}/${rejecting.id}/reject`, { reason });
    await refresh();
    toast(t("Time entry rejected"));
  };
  const cancel = async (approval: ApprovalView) => {
    try {
      await api.post(`${timeApprovalsApi}/${approval.id}/cancel`, {});
      await refresh();
      toast(t("Approval cancelled"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const approveChosen = async () => {
    try {
      const reply = await api.post<{ message: string }>(`${timeApprovalsApi}/bulk-approve`, { approval_ids: selected });
      toast(reply.message);
      setSelected([]);
      await refresh();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  return (
    <Stack gap="large">
      <PageHead title={t("Time Approvals")} sub={t("Review and approve time entries")} />
      <Grid min={20}>
        <Stack>
          <h2>{t("Pending Approvals")}</h2>
          {pending.data && pending.data.approvals.length > 0 && (
            <Row>
              <Button variant="primary" disabled={selected.length === 0} title={selected.length === 0 ? t("Choose entries first") : undefined} onClick={() => void approveChosen()}>
                {t("Approve chosen")}
              </Button>
            </Row>
          )}
          <ErrorBox error={pending.error} retry={() => void pending.refetch()} />
          {pending.isPending && <Loading />}
          {pending.data && pending.data.approvals.length === 0 && (
            <Card>
              <EmptyState title={t("No pending approvals")} text={t("All time entries have been reviewed.")} />
            </Card>
          )}
          {pending.data?.approvals.map((approval) => (
            <Card
              key={approval.id}
              title={t("Time Entry #{id}", { id: approval.time_entry_id })}
              actions={
                <>
                  <LinkButton to={`/approvals/${approval.id}`} small>
                    {t("View Details")}
                  </LinkButton>
                  {approval.status === "pending" && approval.can_approve && (
                    <>
                      <Button small variant="primary" onClick={() => void approve(approval)}>
                        {t("Approve")}
                      </Button>
                      <Button small variant="danger" onClick={() => setRejecting(approval)}>
                        {t("Reject")}
                      </Button>
                    </>
                  )}
                  {approval.status === "pending" && approval.requested_by === me.user.id && (
                    <Button small onClick={() => void cancel(approval)}>
                      {t("Cancel request")}
                    </Button>
                  )}
                </>
              }
            >
              <Stack gap="small">
                {approval.can_approve && (
                  <label className="check">
                    <input
                      type="checkbox"
                      checked={selected.includes(approval.id)}
                      onChange={(e) =>
                        setSelected(e.target.checked ? [...selected, approval.id] : selected.filter((id) => id !== approval.id))
                      }
                    />
                    <span>{t("Choose this approval")}</span>
                  </label>
                )}
                <ApprovalFacts approval={approval} />
                {approval.request_comment && (
                  <p>
                    <strong>{t("Request comment")}</strong>
                    <br />
                    <Data>{approval.request_comment}</Data>
                  </p>
                )}
              </Stack>
            </Card>
          ))}
        </Stack>

        <Stack>
          <h2>{t("My Requests")}</h2>
          <ErrorBox error={mine.error} retry={() => void mine.refetch()} />
          {mine.isPending && <Loading />}
          {mine.data && mine.data.approvals.length === 0 && (
            <Card>
              <EmptyState
                title={t("No pending requests")}
                text={t("You have no time entry requests awaiting review.")}
              />
            </Card>
          )}
          {mine.data?.approvals.map((approval) => (
            <Card
              key={approval.id}
              title={t("Time Entry #{id}", { id: approval.time_entry_id })}
              actions={
                <>
                  <LinkButton to={`/approvals/${approval.id}`} small>
                    {t("View Details")}
                  </LinkButton>
                  {approval.status === "pending" && (
                    <Button small onClick={() => void cancel(approval)}>
                      {t("Cancel request")}
                    </Button>
                  )}
                </>
              }
            >
              <Stack gap="small">
                <p>
                  <ApprovalBadge status={approval.status} />
                </p>
                <ApprovalFacts approval={approval} />
                {approval.request_comment && (
                  <p>
                    <strong>{t("Request comment")}</strong>
                    <br />
                    <Data>{approval.request_comment}</Data>
                  </p>
                )}
              </Stack>
            </Card>
          ))}
        </Stack>
      </Grid>

      <RejectDialog
        open={rejecting !== null}
        title={t("Reject Time Entry")}
        onClose={() => setRejecting(null)}
        onReject={reject}
      />
    </Stack>
  );
}
