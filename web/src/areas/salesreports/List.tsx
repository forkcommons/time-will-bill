import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Dialog,
  EmptyState,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Option,
  type Values,
} from "../../kit";
import type { Mapping } from "./types/index.ts";

const mappingsApi = "/api/salesman-email-mappings";

const emailTypes = (): Option[] => [
  { value: "direct", label: t("Direct Email Address") },
  { value: "pattern", label: t("Pattern (e.g., {value}@test.de)") },
  { value: "domain", label: t("Domain (e.g., test.de)") },
];

const fields = (): Field[] => [
  {
    name: "salesman_initial",
    label: t("Salesman Initial"),
    type: "text",
    required: true,
    help: t("The salesman initial from client custom fields (e.g., MM for Max Mustermann)"),
  },
  { name: "emailType", label: t("Email Configuration"), type: "choice", required: true, options: emailTypes() },
  { name: "email_address", label: t("Email Address"), type: "text", placeholder: "name@example.test", showIf: (v) => v.emailType === "direct" },
  {
    name: "email_pattern",
    label: t("Pattern"),
    type: "text",
    placeholder: "{value}@example.test",
    showIf: (v) => v.emailType === "pattern",
  },
  {
    name: "domain",
    label: t("Domain"),
    type: "text",
    placeholder: "example.test",
    help: t("Will generate: {initial}@domain"),
    showIf: (v) => v.emailType === "domain",
  },
  { name: "notes", label: t("Notes"), type: "textarea", placeholder: t("Additional notes about this mapping") },
  { name: "is_active", label: t("Active"), type: "switch" },
];

function textOrNull(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  const text = String(value).trim();
  return text === "" ? null : text;
}

function previewOf(values: Values): string {
  const initial = String(values.salesman_initial ?? "").trim().toUpperCase();
  if (!initial) return "";
  const kind = String(values.emailType ?? "direct");
  if (kind === "direct") return textOrNull(values.email_address) ?? "";
  if (kind === "pattern") {
    const pattern = textOrNull(values.email_pattern);
    return pattern ? pattern.replaceAll("{value}", initial) : "";
  }
  const domain = textOrNull(values.domain);
  return domain ? `${initial}@${domain}` : "";
}

function valuesOf(mapping: Mapping | null): Values {
  const emailType = mapping?.email_address ? "direct" : mapping?.email_pattern ? "pattern" : mapping?.domain ? "domain" : "direct";
  return {
    salesman_initial: mapping?.salesman_initial ?? "",
    emailType,
    email_address: mapping?.email_address ?? "",
    email_pattern: mapping?.email_pattern ?? "",
    domain: mapping?.domain ?? "",
    notes: mapping?.notes ?? "",
    is_active: mapping?.is_active ?? true,
  };
}

export default function SalesmanEmailMappings() {
  const client = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState<Mapping | null | undefined>(undefined);
  const [deleting, setDeleting] = useState<Mapping | null>(null);
  const [preview, setPreview] = useState("");
  const query = useQuery({
    queryKey: ["salesman-email-mappings"],
    queryFn: () => api.get<{ mappings: Mapping[] }>(mappingsApi),
  });

  const open = (mapping: Mapping | null) => {
    setEditing(mapping);
    setPreview(previewOf(valuesOf(mapping)));
  };
  const close = () => setEditing(undefined);
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["salesman-email-mappings"] });
  };
  const save = async (values: Values) => {
    const kind = String(values.emailType ?? "direct");
    const chosen =
      kind === "direct" ? textOrNull(values.email_address) : kind === "pattern" ? textOrNull(values.email_pattern) : textOrNull(values.domain);
    if (!chosen) throw new Error(t("Enter an email address, a pattern or a domain."));
    const payload: Record<string, unknown> = {
      email_address: kind === "direct" ? textOrNull(values.email_address) : null,
      email_pattern: kind === "pattern" ? textOrNull(values.email_pattern) : null,
      domain: kind === "domain" ? textOrNull(values.domain) : null,
      notes: values.notes ?? null,
      is_active: Boolean(values.is_active),
    };
    const body = { ...payload, salesman_initial: values.salesman_initial };
    if (editing) {
      await api.put(`${mappingsApi}/${editing.id}`, body);
      toast(t("Mapping updated successfully"));
    } else {
      await api.post(mappingsApi, body);
      toast(t("Mapping created successfully"));
    }
    await refresh();
    close();
  };
  const remove = async () => {
    if (!deleting) return;
    await api.del(`${mappingsApi}/${deleting.id}`);
    await refresh();
    toast(t("Mapping deleted successfully"));
  };

  const initialValues = valuesOf(editing ?? null);
  return (
    <Stack gap="large">
      <PageHead
        title={t("Salesman Email Mappings")}
        sub={t("Configure email addresses for salesman-based report distribution")}
        actions={<Button variant="primary" onClick={() => open(null)}>{t("Add Mapping")}</Button>}
      />
      {query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : null}
      {query.isPending ? (
        <Loading />
      ) : (
        <Card title={t("Email Mappings")}>
          {(query.data?.mappings.length ?? 0) === 0 ? (
            <EmptyState
              title={t("No mappings configured")}
              text={t('Click "Add Mapping" to create one.')}
            >
              <Button variant="primary" onClick={() => open(null)}>{t("Add Mapping")}</Button>
            </EmptyState>
          ) : (
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Salesman Initial")}</th>
                  <th scope="col">{t("Email Address")}</th>
                  <th scope="col">{t("Pattern/Domain")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col" className="end">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {query.data!.mappings.map((mapping) => (
                  <tr key={mapping.id}>
                    <td data-label={t("Salesman Initial")}>
                      <Badge tone="info">{mapping.salesman_initial}</Badge>
                    </td>
                    <td data-label={t("Email Address")}>
                      {mapping.resolved_email ? <span data-raw="">{mapping.resolved_email}</span> : "—"}
                    </td>
                    <td data-label={t("Pattern/Domain")}>
                      <span data-raw="">{mapping.email_pattern ?? mapping.domain ?? mapping.email_address ?? "-"}</span>
                    </td>
                    <td data-label={t("Status")}>
                      <Badge tone={mapping.is_active ? "good" : "neutral"}>{mapping.is_active ? t("Active") : t("Inactive")}</Badge>
                    </td>
                    <td data-label={t("Actions")} className="end">
                      <Button small onClick={() => open(mapping)}>{t("Edit")}</Button>{" "}
                      <Button small variant="danger" onClick={() => setDeleting(mapping)}>{t("Delete")}</Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </Card>
      )}

      <Dialog open={editing !== undefined} title={editing ? t("Edit Email Mapping") : t("Add Email Mapping")} onClose={close}>
        <Form
          noGuard
          key={editing?.id ?? "new"}
          fields={fields()}
          values={initialValues}
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={close}
          onChange={(next) => setPreview(previewOf(next))}
          onSubmit={save}
        >
          {preview && (
            <p>
              <span className="muted">{t("Preview:")}</span> <strong data-raw="">{preview}</strong>
            </p>
          )}
        </Form>
      </Dialog>

      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Email Mapping")}
        lost={t("Are you sure you want to delete this mapping?")}
        label={t("Delete")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
