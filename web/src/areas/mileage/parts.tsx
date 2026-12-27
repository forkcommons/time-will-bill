// Pieces that the mileage and per diem screens share.
import { api, Badge, Dialog, Form, t, type Option, type Tone, type Values } from "../../kit";
import type { ClaimStatus } from "./types/index.ts";

export const mileageApi = "/api/v1/mileage";
export const perDiemApi = "/api/v1/per-diems";
export const ratesApi = "/api/v1/per-diem-rates";

export const statuses = (): { value: ClaimStatus; label: string }[] => [
  { value: "pending", label: t("Pending") },
  { value: "approved", label: t("Approved") },
  { value: "rejected", label: t("Rejected") },
  { value: "reimbursed", label: t("Reimbursed") },
];

export const statusTone: Record<ClaimStatus, Tone> = {
  pending: "warn",
  approved: "good",
  rejected: "bad",
  reimbursed: "info",
};

export function StatusBadge({ status }: { status: ClaimStatus }) {
  return (
    <Badge tone={statusTone[status]}>
      {statuses().find((s) => s.value === status)?.label ?? status}
    </Badge>
  );
}

/** The currencies of the old program. The code is also the label. */
export const CURRENCIES = [
  "USD", "EUR", "GBP", "JPY", "AUD", "CAD", "CHF", "CNY",
  "SEK", "NOK", "DKK", "PLN", "BRL", "INR", "ZAR", "MXN",
];

export const currencyOptions = (): Option[] => CURRENCIES.map((code) => ({ value: code, label: code }));

export const vehicleTypes = (): Option[] => [
  { value: "car", label: t("Car") },
  { value: "motorcycle", label: t("Motorcycle") },
  { value: "van", label: t("Van") },
  { value: "truck", label: t("Truck") },
];

/** A chosen project or client in a SearchChoice field when a form opens with a stored row. */
export const chosen = (id: number | null | undefined, name: string | null | undefined): Option | null =>
  id === null || id === undefined ? null : { value: id, label: name ?? String(id) };

export const isAdmin = (me: { user: { is_admin: boolean } }) => me.user.is_admin;

/** Bulk status change used by both lists (old "Change Status" bulk menu). */
export function ChangeStatusDialog({ open, ids, path, onClose, onSubmitted }: {
  open: boolean;
  ids: (string | number)[];
  path: string;
  onClose: () => void;
  onSubmitted: (ids: (string | number)[]) => Promise<unknown> | void;
}) {
  const submit = async (values: Values) => {
    const rejected = values.status === "rejected";
    await api.post(path, {
      ids,
      status: values.status,
      ...(rejected ? { rejection_reason: values.rejection_reason } : {}),
    });
    await onSubmitted(ids);
    onClose();
  };
  return (
    <Dialog open={open} title={t("Change Status")} onClose={onClose}>
      <Form
        fields={[
          { name: "status", label: t("Status"), type: "choice", required: true, options: statuses() },
          {
            name: "rejection_reason",
            label: t("Reason"),
            type: "textarea",
            required: true,
            showIf: (values) => values.status === "rejected",
            placeholder: t("Explain why these entries are rejected"),
          },
        ]}
        submitLabel={t("Update Status")}
        onCancel={onClose}
        onSubmit={submit}
      />
    </Dialog>
  );
}
