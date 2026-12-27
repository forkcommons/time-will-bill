import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  Dialog,
  ErrorBox,
  Facts,
  Form,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import { useState } from "react";
import type { PayrollSyncLog, PayrollTemplate } from "./types/index.ts";

interface TemplatesReply {
  templates: PayrollTemplate[];
  logs: PayrollSyncLog[];
  default_columns: string[];
  groupings: string[];
  formats: string[];
  providers: string[];
}

export default function PayrollTemplates() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<PayrollTemplate | null>(null);
  const [confirmPush, setConfirmPush] = useState<Values | null>(null);
  const [busy, setBusy] = useState(false);
  const query = useQuery({
    queryKey: ["links", "payroll_templates"],
    queryFn: () => api.get<TemplatesReply>("/api/v1/payroll-templates"),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const data = query.data!;
  const refresh = () => client.invalidateQueries({ queryKey: ["links", "payroll_templates"] });
  const groupingOptions = data.groupings.map((value) => ({ value, label: value === "week" ? t("Week") : value === "day" ? t("Day") : t("Project") }));
  const formatOptions = data.formats.map((value) => ({ value, label: value.toUpperCase() }));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Payroll Export Templates")}
        sub={t("Configure column sets and grouping for payroll downloads")}
        back={{ to: "/integrations", label: t("Integrations") }}
      />
      <Stack gap="small">
        <h2>{t("Existing templates")}</h2>
        {data.templates.length === 0 ? (
          <p className="muted">{t("No templates yet.")}</p>
        ) : (
          data.templates.map((template) => (
            <Card
              key={template.id}
              title={template.name}
              actions={
                <Row>
                  {template.is_default && <Badge tone="good">{t("Default")}</Badge>}
                  {template.is_builtin && <Badge tone="neutral">{t("Built-in")}</Badge>}
                  {!template.is_builtin && (
                    <Button small variant="danger" onClick={() => setDeleting(template)}>{t("Delete")}</Button>
                  )}
                </Row>
              }
            >
              <Form
                fields={[
                  {
                    name: "name",
                    label: t("Name"),
                    type: "text",
                    required: true,
                  },
                  {
                    name: "columns",
                    label: t("Columns (comma-separated)"),
                    type: "text",
                    help: t("The columns of the downloaded file, in order."),
                  },
                  { name: "grouping", label: t("Grouping"), type: "choice", options: groupingOptions },
                  { name: "format", label: t("Format"), type: "choice", options: formatOptions },
                  { name: "delimiter", label: t("Delimiter"), type: "text" },
                  { name: "is_default", label: t("Default"), type: "switch" },
                ]}
                values={{
                  name: template.name,
                  columns: template.columns.join(", "),
                  grouping: template.grouping,
                  format: template.format,
                  delimiter: template.delimiter,
                  is_default: template.is_default,
                }}
                submitLabel={t("Save")}
                onSubmit={async (values: Values) => {
                  const body: Record<string, unknown> = { ...values };
                  if (template.is_builtin) delete body.name;
                  await api.put(`/api/v1/payroll-templates/${template.id}`, body);
                  await refresh();
                  toast(t("Template updated"));
                }}
              />
            </Card>
          ))
        )}
      </Stack>
      <Card title={t("Create template")}>
        <Form
          fields={[
            { name: "name", label: t("Name"), type: "text", required: true },
            { name: "columns", label: t("Columns (comma-separated)"), type: "text" },
            { name: "grouping", label: t("Grouping"), type: "choice", options: groupingOptions },
            { name: "format", label: t("Format"), type: "choice", options: formatOptions },
            { name: "delimiter", label: t("Delimiter"), type: "text" },
            { name: "is_default", label: t("Set as default"), type: "switch" },
          ]}
          values={{
            name: "",
            columns: data.default_columns.join(", "),
            grouping: "week",
            format: "csv",
            delimiter: ",",
            is_default: false,
          }}
          submitLabel={t("Create")}
          onSubmit={async (values: Values) => {
            await api.post("/api/v1/payroll-templates", values);
            await refresh();
            toast(t("Payroll template created"));
          }}
        />
      </Card>
      <Card title={t("Push a payroll period")}>
        <Form
          fields={[
            {
              name: "provider",
              label: t("Payroll provider"),
              type: "choice",
              required: true,
              options: data.providers.map((value) => ({
                value,
                label: value === "gusto" ? t("Gusto") : t("ADP Workforce Now"),
              })),
            },
            { name: "start_date", label: t("Start date"), type: "date", required: true },
            { name: "end_date", label: t("End date"), type: "date", required: true },
          ]}
          values={{ provider: data.providers[0] ?? "gusto", start_date: "", end_date: "" }}
          submitLabel={t("Push payroll")}
          onSubmit={async (values: Values) => {
            setBusy(true);
            try {
              const reply = await api.post<{ success: boolean; synced: number; message: string }>("/api/v1/payroll-sync", values);
              await refresh();
              toast(reply.message, { tone: reply.success ? "good" : "bad" });
            } catch (error) {
              if (error instanceof ApiError && error.code === "payroll_already_pushed") {
                setConfirmPush(values);
                return;
              }
              toast((error as Error).message, { tone: "bad" });
            } finally {
              setBusy(false);
            }
          }}
        />
        {busy && <span className="muted">{t("Working...")}</span>}
      </Card>
      <Stack gap="small">
        <h2>{t("Recent pushes")}</h2>
        {data.logs.length === 0 ? (
          <p className="muted">{t("No payroll pushes yet.")}</p>
        ) : (
          data.logs.map((log) => (
            <Card key={log.id} title={log.provider === "gusto" ? t("Gusto") : t("ADP Workforce Now")}>
              <Facts
                items={[
                  [t("Status"), <Badge tone={log.status === "success" ? "good" : log.status === "failed" ? "bad" : "neutral"}>{log.status === "success" ? t("Success") : log.status === "failed" ? t("Failed") : t("Pending")}</Badge>],
                  [t("Period"), <span><DateText value={log.period_start} /> – <DateText value={log.period_end} /></span>],
                  [t("Employees"), <Data>{String(log.employee_count)}</Data>],
                  [t("Hours"), <Data>{String(log.hours_total)}</Data>],
                  ...(log.external_batch_id ? ([[t("Batch"), <Data>{log.external_batch_id}</Data>]] as [string, React.ReactNode][]) : []),
                  ...(log.error_message ? ([[t("Error"), <Data>{log.error_message}</Data>]] as [string, React.ReactNode][]) : []),
                  [t("When"), <DateText value={log.created_at} />],
                ]}
              />
            </Card>
          ))
        )}
      </Stack>
      <Dialog
        open={confirmPush !== null}
        title={t("Push this period again?")}
        onClose={() => setConfirmPush(null)}
        actions={
          <>
            <Button onClick={() => setConfirmPush(null)}>{t("Cancel")}</Button>
            <Button
              variant="danger"
              disabled={busy}
              onClick={() => {
                const values = confirmPush;
                setConfirmPush(null);
                if (!values) return;
                setBusy(true);
                void api
                  .post<{ success: boolean; synced: number; message: string }>("/api/v1/payroll-sync", { ...values, confirm: true })
                  .then(async (reply) => {
                    await refresh();
                    toast(reply.message, { tone: reply.success ? "good" : "bad" });
                  })
                  .catch((error: unknown) => toast((error as Error).message, { tone: "bad" }))
                  .finally(() => setBusy(false));
              }}
            >
              {t("Push again")}
            </Button>
          </>
        }
      >
        <p>{t("A payroll for this period was already pushed. Push it again only if you are sure.")}</p>
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete this template?")}
        lost={t("The template and its columns are lost. Downloads that used it are not changed.")}
        label={t("Delete")}
        onClose={() => setDeleting(null)}
        onDelete={async () => {
          if (!deleting) return;
          await api.post(`/api/v1/payroll-templates/${deleting.id}/delete`, {});
          setDeleting(null);
          await refresh();
          toast(t("Template deleted"));
        }}
      />
    </Stack>
  );
}
