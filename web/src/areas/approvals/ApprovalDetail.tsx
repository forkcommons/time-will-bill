import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Button,
  Card,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Grid,
  Hours,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useLive,
  useMe,
  useToast,
} from "../../kit";
import { ApprovalBadge, RejectDialog, timeApprovalsApi } from "./parts.tsx";
import type { ApprovalView } from "./types/index.ts";

interface ApprovalReply {
  approval: ApprovalView;
}

interface ActionResult {
  success: boolean;
  message: string;
  approval: ApprovalView;
}

export default function ApprovalDetailPage() {
  const { id } = useParams();
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const [rejecting, setRejecting] = useState(false);
  const [comment, setComment] = useState("");
  const query = useQuery({
    queryKey: ["approvals", "one", id],
    queryFn: () => api.get<ApprovalReply>(`${timeApprovalsApi}/${id}`),
    enabled: id !== undefined,
  });
  useLive("time_entry_approval.", () => void query.refetch());

  if (!query.data) {
    return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  }
  const approval = query.data.approval;
  const entry = approval.time_entry;
  const mine = approval.requested_by === me.user.id;
  const refresh = () => client.invalidateQueries({ queryKey: ["approvals"] });

  const approve = async () => {
    try {
      const reply = await api.post<ActionResult>(`${timeApprovalsApi}/${approval.id}/approve`, { comment: comment || null });
      await refresh();
      toast(reply.message);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const reject = async (reason: string) => {
    await api.post(`${timeApprovalsApi}/${approval.id}/reject`, { reason });
    await refresh();
    toast(t("Time entry rejected"));
  };
  const cancel = async () => {
    try {
      await api.post(`${timeApprovalsApi}/${approval.id}/cancel`, {});
      await refresh();
      toast(t("Approval cancelled"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const entryFacts: [string, ReactNode][] = [
    [t("Entry ID"), <span data-fmt="">#{entry.id}</span>],
    [t("Duration"), <Hours seconds={entry.duration_seconds} />],
    [t("Date"), <DateText value={entry.work_date} />],
  ];
  if (entry.project_name) {
    entryFacts.push([t("Project"), <Data>{entry.project_name}</Data>]);
  } else if (entry.client_name) {
    entryFacts.push([
      t("Client"),
      <span>
        <Data>{entry.client_name}</Data> <span className="muted">({t("Direct")})</span>
      </span>,
    ]);
  } else {
    entryFacts.push([t("Project"), <span className="muted">{t("No Project")}</span>]);
  }
  if (entry.task_name) {
    entryFacts.push([t("Task"), <Data>{entry.task_name}</Data>]);
  }
  if (entry.notes) {
    entryFacts.push([t("Notes"), <span data-raw="">{entry.notes}</span>]);
  }

  const approvalFacts: [string, ReactNode][] = [
    [t("Status"), <ApprovalBadge status={approval.status} />],
    [t("Requested by"), <Data>{approval.requester_username ?? "—"}</Data>],
    [t("Requested at"), <DateText value={approval.requested_at} />],
  ];
  if (approval.approver_username) {
    approvalFacts.push([t("Approved by"), <Data>{approval.approver_username}</Data>]);
  }
  if (approval.approved_at) {
    approvalFacts.push([t("Approved at"), <DateText value={approval.approved_at} />]);
  }
  if (approval.request_comment) {
    approvalFacts.push([t("Request comment"), <span data-raw="">{approval.request_comment}</span>]);
  }
  if (approval.approval_comment) {
    approvalFacts.push([t("Approval comment"), <span data-raw="">{approval.approval_comment}</span>]);
  }
  if (approval.rejection_reason) {
    approvalFacts.push([t("Rejection reason"), <span data-raw="">{approval.rejection_reason}</span>]);
  }
  if (approval.approval_level > 1 || approval.parent_approval_id !== null) {
    approvalFacts.push([t("Approval level"), <Num value={approval.approval_level} />]);
  }

  const canAct = approval.status === "pending" && approval.can_approve;
  const canCancel = approval.status === "pending" && mine;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Approval Details")}
        sub={t("Review time entry approval request")}
        back={{ to: "/approvals", label: t("Time Approvals") }}
        actions={
          <>
            {canAct && (
              <>
                <Button variant="primary" onClick={() => void approve()}>
                  {t("Approve")}
                </Button>
                <Button variant="danger" onClick={() => setRejecting(true)}>
                  {t("Reject")}
                </Button>
              </>
            )}
            {canCancel && <Button onClick={() => void cancel()}>{t("Cancel Request")}</Button>}
          </>
        }
      />
      <Grid min={20}>
        <Card title={t("Time Entry Details")}>
          <Facts items={entryFacts} />
        </Card>
        <Card title={t("Approval Information")}>
          <Facts items={approvalFacts} />
        </Card>
      </Grid>
      {canAct && (
        <Card title={t("Approval comment")}>
          <label className="field">
            <span>{t("Comment")}</span>
            <input type="text" value={comment} onChange={(e) => setComment(e.target.value)} />
          </label>
        </Card>
      )}
      <RejectDialog
        open={rejecting}
        title={t("Reject Time Entry")}
        onClose={() => setRejecting(false)}
        onReject={reject}
      />
    </Stack>
  );
}
