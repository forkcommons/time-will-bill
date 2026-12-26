// Pieces that the screens of this area share.
import { useState } from "react";
import { Badge, Button, Dialog, ErrorBox, Stack, t, type Tone } from "../../kit";
import type { ApprovalStatus, TimesheetPeriodStatus } from "./types/index.ts";

export const approvalsApi = "/api/v1/approvals";
export const timeApprovalsApi = "/api/v1/time-entry-approvals";
export const periodsApi = "/api/v1/timesheet-periods";
export const policyApi = "/api/v1/timesheet-policy";
export const lockedPeriodsCsv = "/api/v1/reports/locked-periods.csv";

export const approvalStatuses = (): { value: ApprovalStatus; label: string }[] => [
  { value: "pending", label: t("Pending") },
  { value: "approved", label: t("Approved") },
  { value: "rejected", label: t("Rejected") },
  { value: "cancelled", label: t("Cancelled") },
];

export const periodStatuses = (): { value: TimesheetPeriodStatus; label: string }[] => [
  { value: "draft", label: t("Draft") },
  { value: "submitted", label: t("Submitted") },
  { value: "approved", label: t("Approved") },
  { value: "rejected", label: t("Rejected") },
  { value: "closed", label: t("Closed") },
];

const approvalTone: Record<ApprovalStatus, Tone> = {
  pending: "warn",
  approved: "good",
  rejected: "bad",
  cancelled: "neutral",
};

const periodTone: Record<TimesheetPeriodStatus, Tone> = {
  draft: "neutral",
  submitted: "info",
  approved: "good",
  rejected: "bad",
  closed: "warn",
};

export function ApprovalBadge({ status }: { status: ApprovalStatus }) {
  return (
    <Badge tone={approvalTone[status]}>
      {approvalStatuses().find((s) => s.value === status)?.label ?? status}
    </Badge>
  );
}

export function PeriodBadge({ status }: { status: TimesheetPeriodStatus }) {
  return (
    <Badge tone={periodTone[status]}>
      {periodStatuses().find((s) => s.value === status)?.label ?? status}
    </Badge>
  );
}

/** Asks for the reason of a rejection and sends it. */
export function RejectDialog({
  open,
  title,
  onClose,
  onReject,
}: {
  open: boolean;
  title: string;
  onClose: () => void;
  onReject: (reason: string) => Promise<unknown>;
}) {
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [missing, setMissing] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const close = () => {
    if (busy) return;
    setReason("");
    setMissing(false);
    setError(null);
    onClose();
  };
  const submit = async () => {
    if (!reason.trim()) {
      setMissing(true);
      return;
    }
    setMissing(false);
    setBusy(true);
    setError(null);
    try {
      await onReject(reason.trim());
      setReason("");
      setBusy(false);
      onClose();
    } catch (e) {
      setError(e);
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      title={title}
      onClose={close}
      actions={
        <>
          <Button onClick={close}>{t("Cancel")}</Button>
          <Button variant="danger" disabled={busy} onClick={() => void submit()}>
            {t("Reject")}
          </Button>
        </>
      }
    >
      <Stack gap="small">
        <label className="field">
          <span>{t("Reason for rejection")}</span>
          <textarea
            data-autofocus
            rows={4}
            required
            value={reason}
            onChange={(e) => {
              setReason(e.target.value);
              setMissing(false);
            }}
          />
        </label>
        {missing && (
          <p className="field-error" role="alert">
            {t("Enter the reason for the rejection.")}
          </p>
        )}
        <ErrorBox error={error} />
      </Stack>
    </Dialog>
  );
}
