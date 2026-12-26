import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useNavigate } from "react-router";
import { api, Button, Card, Data, Dialog, EmptyState, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { communicationTypes, directions, labelOf, templatesApi } from "./parts.tsx";
import type { CommunicationTemplate } from "./types/index.ts";

export default function CommunicationTemplates() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState<CommunicationTemplate | null>(null);
  const [open, setOpen] = useState(false);
  const templates = useQuery({
    queryKey: ["communication-templates"],
    queryFn: () => api.get<{ templates: CommunicationTemplate[] }>(templatesApi),
  });
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["communication-templates"] });
  };
  const save = async (values: Values) => {
    const body = {
      name: values.name,
      type: values.type,
      direction: values.direction,
      subject: values.subject,
      content: values.content,
    };
    if (editing) await api.put(`${templatesApi}/${editing.id}`, body);
    else await api.post(templatesApi, body);
    await refresh();
    setOpen(false);
    setEditing(null);
    toast(editing ? t("Template updated") : t("Template created"));
  };
  const fields = () => [
    { name: "name", label: t("Name"), type: "text" as const, required: true },
    { name: "type", label: t("Type"), type: "choice" as const, options: communicationTypes() },
    { name: "direction", label: t("Direction"), type: "choice" as const, options: directions() },
    { name: "subject", label: t("Subject"), type: "text" as const },
    { name: "content", label: t("Content"), type: "textarea" as const },
  ];
  if (templates.isError) return <ErrorBox error={templates.error} retry={() => void templates.refetch()} />;
  if (!templates.data) return <Loading />;
  const list = templates.data.templates;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Communication Templates")}
        sub={t("Reusable templates when logging contact communications")}
        back={{ to: "/clients", label: t("Clients") }}
        actions={<Button variant="primary" onClick={() => { setEditing(null); setOpen(true); }}>{t("New Template")}</Button>}
      />
      <Card>
        {list.length === 0 && (
          <EmptyState title={t("No templates yet")} text={t("Make a template so logging a communication takes a few clicks.")}>
            <Button variant="primary" onClick={() => { setEditing(null); setOpen(true); }}>{t("New Template")}</Button>
          </EmptyState>
        )}
        {list.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Name")}</th>
                  <th scope="col">{t("Type")}</th>
                  <th scope="col">{t("Subject")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {list.map((template) => (
                  <tr key={template.id}>
                    <td data-label={t("Name")}><Data>{template.name}</Data></td>
                    <td data-label={t("Type")}><Data>{labelOf(communicationTypes(), template.type)}</Data></td>
                    <td data-label={t("Subject")}><Data>{template.subject ?? "—"}</Data></td>
                    <td data-label={t("Actions")}>
                      <Button small onClick={() => { setEditing(template); setOpen(true); }}>{t("Edit")}</Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <Dialog title={editing ? t("Edit Template") : t("New Template")} open={open} onClose={() => { setOpen(false); setEditing(null); }} wide>
        <Form
          fields={fields()}
          values={
            editing
              ? { name: editing.name, type: editing.type, direction: editing.direction, subject: editing.subject, content: editing.content }
              : { type: "email", direction: "outbound" }
          }
          submitLabel={t("Save")}
          onCancel={() => { setOpen(false); setEditing(null); }}
          onSubmit={save}
        />
      </Dialog>
      <p><Button onClick={() => void navigate("/clients")}>{t("Back to Clients")}</Button></p>
    </Stack>
  );
}
