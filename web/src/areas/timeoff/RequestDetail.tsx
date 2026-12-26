import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Hours,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useMe,
  useToast,
} from "../../kit";
import { halfDayText, StatusBadge, timeOffApi } from "./parts.tsx";
import type { RequestDetailReply } from "./types/index.ts";

function HoursOrDash({ value }: { value: number | null }) {
  if (value === null) return <span className="muted">—</span>;
  return <Hours hours={value} />;
}

export default function RequestDetail() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const [comment, setComment] = useState("");
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<unknown>(null);
  const [asking, setAsking] = useState(false);
  const query = useQuery({
    queryKey: ["time_off", "request", id],
    queryFn: () => api.get<RequestDetailReply>(`${timeOffApi}/requests/${id}`),
    enabled: id !== undefined,
  });
  useLive("time_off.", () => void query.refetch());

  const head = (
    <PageHead
      title={t("Time-off request")}
      back={{ to: "/time-off", label: t("Time off") }}
      actions={
        query.data ? (
          <>
            <a className="btn" href={`${timeOffApi}/requests/${query.data.time_off_request.id}/pdf`} download>{t("PDF")}</a>
            {canCancel(query.data, me.user.id) && (
              <Button variant="danger" disabled={busy} onClick={() => void cancel()}>{t("Cancel request")}</Button>
            )}
            {canDelete(query.data, me.user.id) && (
              <Button variant="danger" onClick={() => setAsking(true)}>{t("Delete")}</Button>
            )}
          </>
        ) : undefined
      }
    />
  );
  if (!query.data) {
    return (
      <Stack gap="large">
        {head}
        {query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />}
      </Stack>
    );
  }
  const { time_off_request: req, can_approve } = query.data;
  const pending = req.status === "submitted" || req.status === "draft";
  const halfDays = halfDayText(req);

  const review = async (approve: boolean) => {
    setBusy(true);
    setActionError(null);
    try {
      await api.post(`${timeOffApi}/requests/${req.id}/${approve ? "approve" : "reject"}`, { comment });
      toast(approve ? t("Time-off request approved.") : t("Time-off request rejected."));
      setComment("");
      await client.invalidateQueries({ queryKey: ["time_off"] });
    } catch (e) {
      setActionError(e);
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    await api.del(`${timeOffApi}/requests/${req.id}`);
    toast(t("Time-off request deleted."));
    await client.invalidateQueries({ queryKey: ["time_off"] });
    await navigate("/time-off");
  };

  const cancel = async () => {
    setBusy(true);
    setActionError(null);
    try {
      await api.post(`${timeOffApi}/requests/${req.id}/cancel`, {});
      toast(t("Time-off request cancelled."));
      await client.invalidateQueries({ queryKey: ["time_off"] });
    } catch (e) {
      setActionError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Stack gap="large">
      {head}
      <Card>
        <Facts
          items={[
            [t("Status"), <StatusBadge status={req.status} />],
            [t("Person"), <Data>{req.user_name ?? "—"}</Data>],
            [t("Leave type"), <Data>{req.leave_type ?? "—"}</Data>],
            [t("From"), <DateText value={req.start_date} />],
            [t("To"), <DateText value={req.end_date} />],
            [t("Requested hours"), <HoursOrDash value={req.requested_hours} />],
            [t("Submitted"), <DateText value={req.submitted_at} />],
            [t("Reviewed"), <DateText value={req.reviewed_at} />],
          ]}
        />
        {halfDays && <p>{halfDays}</p>}
        {req.requested_comment && (
          <Stack gap="small">
            <h3>{t("Comment")}</h3>
            <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{req.requested_comment}</p>
          </Stack>
        )}
        {req.review_comment && (
          <Stack gap="small">
            <h3>{t("Review comment")}</h3>
            <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{req.review_comment}</p>
          </Stack>
        )}
      </Card>

      {can_approve && pending && (
        <Card title={t("Approve or reject")}>
          <Stack>
            <ErrorBox error={actionError} />
            <div className="field">
              <label htmlFor="review-comment">{t("Comment")}</label>
              <textarea id="review-comment" rows={3} value={comment} onChange={(e) => setComment(e.target.value)} />
            </div>
            <Row>
              <Button variant="primary" disabled={busy} onClick={() => void review(true)}>{t("Approve")}</Button>
              <Button variant="danger" disabled={busy} onClick={() => void review(false)}>{t("Reject")}</Button>
            </Row>
          </Stack>
        </Card>
      )}

      <ConfirmDelete
        open={asking}
        title={t("Delete time-off request")}
        lost={t("The request and its dates are deleted. This cannot be undone.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}

function canDelete(data: RequestDetailReply, meId: number): boolean {
  const req = data.time_off_request;
  const open = req.status === "draft" || req.status === "submitted" || req.status === "cancelled";
  return open && (req.user_id === meId || data.can_approve);
}

function canCancel(data: RequestDetailReply, meId: number): boolean {
  const req = data.time_off_request;
  if (req.status === "approved") return data.can_approve;
  const waiting = req.status === "draft" || req.status === "submitted";
  return waiting && (req.user_id === meId || data.can_approve);
}
