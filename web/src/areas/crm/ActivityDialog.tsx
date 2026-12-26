import { useQueryClient } from "@tanstack/react-query";
import { api, Dialog, Form, t, useSettings, useToast } from "../../kit";
import { activityStatusOptions, activityTypeOptions, instantOf, localParts } from "./parts.tsx";

/** The old activity form of a lead or a deal, as a dialog on its page. */
export default function ActivityDialog({ kind, parentId, open, onClose }: { kind: "lead" | "deal"; parentId: string; open: boolean; onClose: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const now = localParts(new Date().toISOString(), settings.timezone);
  const base = `/api/v1/${kind}s/${parentId}/activities`;
  return (
    <Dialog open={open} title={t("Add Activity")} onClose={onClose}>
      <Form
        noGuard
        fields={[
          { name: "type", label: t("Type"), type: "choice", required: true, options: activityTypeOptions() },
          { name: "status", label: t("Status"), type: "choice", required: true, options: activityStatusOptions() },
          { name: "activity_date", label: t("Activity Date"), type: "date", required: true },
          { name: "activity_time", label: t("Activity Time"), type: "time", required: true },
          { name: "due_date", label: t("Due Date"), type: "date" },
          { name: "due_time", label: t("Due Time"), type: "time" },
          { name: "subject", label: t("Subject"), type: "text", placeholder: t("Brief subject or title") },
          { name: "description", label: t("Description"), type: "textarea" },
        ]}
        values={{ type: "note", status: "completed", activity_date: now.date, activity_time: now.time, due_date: "", due_time: "", subject: "", description: "" }}
        submitLabel={t("Add Activity")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (out) => {
          await api.post(base, {
            type: out.type,
            status: out.status,
            subject: out.subject,
            description: out.description,
            activity_date: instantOf(String(out.activity_date ?? ""), String(out.activity_time ?? ""), settings.timezone),
            due_date: out.due_date ? instantOf(String(out.due_date), String(out.due_time ?? ""), settings.timezone) : null,
          });
          await client.invalidateQueries({ queryKey: [kind === "lead" ? "leads" : "deals"] });
          toast(t("Activity recorded successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}
