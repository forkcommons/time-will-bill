// Time entry approvals: requests waiting for this person, and the person's own pending requests.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  DateText,
  Dialog,
  ErrorBox,
  Facts,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  Tabs,
  useMe,
  useToast,
} from "../../kit";
import { hm } from "./parts.tsx";
import type { Approval } from "./types/index.ts";

function ApprovalCard({ approval, onChanged }: { approval: Approval; onChanged: () => Promise<void> }) {
  const toast = useToast();
  const client = useQueryClient();
  const me = useMe();
  const [rejectOpen, setRejectOpen] = useState(false);
  const [reason, setReason] = useState("");
  const [comment, setComment] = useState("");
  const act = async (path: string, body?: unknown, success?: string) => {
    try {
      await api.post(path, body);
      if (success) toast(success);
      await onChanged();
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <Card
      title={`#${approval.id} · ${t("Level {level}", { level: approval.approval_level })}`}
      actions={<Badge tone={approval.status === "pending" ? "warn" : approval.status === "approved" ? "good" : "neutral"}>{approval.status}</Badge>}
    >
      <Stack gap="small">
        <Facts
          items={[
            [t("User"), <span data-raw="">{approval.entry_user ?? "–"}</span>],
            [t("Project"), <span data-raw="">{approval.project_name ?? approval.client_name ?? "–"}</span>],
            [t("Task"), <span data-raw="">{approval.task_name ?? "–"}</span>],
            [t("Day"), <DateText value={approval.work_date} />],
            [t("Duration"), <span className="num" data-fmt="">{hm(approval.duration_seconds ?? 0)}</span>],
            [t("Requested"), <DateText value={approval.requested_at} />],
          ]}
        />
        {approval.notes && <p><span data-raw="">{approval.notes}</span></p>}
        {approval.request_comment && <p className="muted">{t("Comment:")} <span data-raw="">{approval.request_comment}</span></p>}
        {approval.status === "pending" && (
          <Stack gap="small">
            <label className="field">
              <span>{t("Comment")}</span>
              <input type="text" value={comment} onChange={(e) => setComment(e.target.value)} />
            </label>
            <Row>
              <Button variant="primary" onClick={() => void act(`/api/v1/time-entry-approvals/${approval.id}/approve`, { comment: comment || null }, t("Time entry approved"))}>
                {t("Approve")}
              </Button>
              <Button variant="danger" onClick={() => { setReason(""); setRejectOpen(true); }}>{t("Reject")}</Button>
              {approval.requested_by === me.user.id && (
                <Button onClick={() => void act(`/api/v1/time-entry-approvals/${approval.id}/cancel`, undefined, t("Approval cancelled"))}>{t("Cancel request")}</Button>
              )}
            </Row>
          </Stack>
        )}
        <Dialog
          open={rejectOpen}
          title={t("Reject")}
          onClose={() => setRejectOpen(false)}
          actions={
            <>
              <Button onClick={() => setRejectOpen(false)}>{t("Cancel")}</Button>
              <Button
                variant="danger"
                onClick={async () => {
                  if (!reason.trim()) {
                    toast(t("Enter why it is rejected."), { tone: "bad" });
                    return;
                  }
                  await act(`/api/v1/time-entry-approvals/${approval.id}/reject`, { reason }, t("Time entry rejected"));
                  setRejectOpen(false);
                  await client.invalidateQueries({ queryKey: ["approvals"] });
                }}
              >
                {t("Reject")}
              </Button>
            </>
          }
        >
          <label className="field">
            <span>{t("Reason")}</span>
            <textarea rows={2} value={reason} onChange={(e) => setReason(e.target.value)} />
          </label>
        </Dialog>
      </Stack>
    </Card>
  );
}

export default function ApprovalsPage() {
  const client = useQueryClient();
  const toast = useToast();
  const pending = useQuery({ queryKey: ["approvals", "pending"], queryFn: () => api.get<{ approvals: Approval[] }>("/api/v1/time-entry-approvals") });
  const mine = useQuery({ queryKey: ["approvals", "mine"], queryFn: () => api.get<{ approvals: Approval[] }>("/api/v1/time-entry-approvals/mine") });
  const [selected, setSelected] = useState<number[]>([]);

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["approvals"] });
  };

  if (pending.isPending || mine.isPending) return <Loading />;

  const pendingList = pending.data?.approvals ?? [];
  const mineList = mine.data?.approvals ?? [];

  return (
    <Stack gap="large">
      <PageHead title={t("Time Approvals")} sub={t("Requests for you, and your own pending requests")} />
      <ErrorBox error={pending.error ?? mine.error} retry={() => { void pending.refetch(); void mine.refetch(); }} />
      <Tabs
        label={t("Approvals")}
        tabs={[
          {
            id: "pending",
            label: t("Waiting for me"),
            content: (
              <Stack>
                {pendingList.length === 0 && <p className="muted">{t("No approvals are waiting for you.")}</p>}
                {pendingList.length > 0 && (
                  <Row>
                    <Button
                      variant="primary"
                      disabled={selected.length === 0}
                      onClick={async () => {
                        try {
                          const reply = await api.post<{ message: string }>("/api/v1/time-entry-approvals/bulk-approve", { approval_ids: selected });
                          toast(reply.message);
                          setSelected([]);
                          await refresh();
                        } catch (e) {
                          toast((e as Error).message, { tone: "bad" });
                        }
                      }}
                    >
                      {t("Approve chosen")}
                    </Button>
                    {pendingList.map((a) => (
                      <label key={a.id} className="check">
                        <input
                          type="checkbox"
                          checked={selected.includes(a.id)}
                          onChange={(e) => setSelected(e.target.checked ? [...selected, a.id] : selected.filter((id) => id !== a.id))}
                        />
                        <span>#{a.id} <span data-raw="">{a.entry_user ?? ""}</span></span>
                      </label>
                    ))}
                  </Row>
                )}
                {pendingList.map((a) => <ApprovalCard key={a.id} approval={a} onChanged={refresh} />)}
              </Stack>
            ),
          },
          {
            id: "mine",
            label: t("My pending requests"),
            content: (
              <Stack>
                {mineList.length === 0 && <p className="muted">{t("You have no pending approval requests.")}</p>}
                {mineList.map((a) => <ApprovalCard key={a.id} approval={a} onChanged={refresh} />)}
              </Stack>
            ),
          },
        ]}
      />
    </Stack>
  );
}
