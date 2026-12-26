import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DataTable,
  Dialog,
  Form,
  Num,
  PageHead,
  Stack,
  t,
  useToast,
  type Page,
  type Values,
} from "../../kit";
import { templatesApi } from "./parts.tsx";
import type { LinkTemplate, LinkTemplateInput } from "./types/index.ts";

export default function LinkTemplatesPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<LinkTemplate | null>(null);
  const [deleting, setDeleting] = useState<LinkTemplate | null>(null);

  const openNew = () => {
    setEditing(null);
    setFormOpen(true);
  };
  const openEdit = (template: LinkTemplate) => {
    setEditing(template);
    setFormOpen(true);
  };

  const save = async (values: Values) => {
    const order = Number(values.order || 0);
    if (!Number.isInteger(order) || order < 0) {
      const text = t("Please enter a whole number, zero or higher.");
      throw new ApiError(422, text, "", { order: text });
    }
    const input: LinkTemplateInput = {
      name: String(values.name ?? ""),
      description: String(values.description ?? ""),
      url_template: String(values.url_template ?? ""),
      icon: String(values.icon ?? ""),
      field_key: String(values.field_key ?? ""),
      is_active: Boolean(values.is_active),
      order,
    };
    if (editing) {
      await api.put(`${templatesApi}/${editing.id}`, input);
      toast(t("Link template updated successfully"));
    } else {
      await api.post(templatesApi, input);
      toast(t("Link template created successfully"));
    }
    await client.invalidateQueries({ queryKey: ["link-templates"] });
    setFormOpen(false);
  };

  const remove = async () => {
    if (!deleting) return;
    await api.del(`${templatesApi}/${deleting.id}`);
    await client.invalidateQueries({ queryKey: ["link-templates"] });
    toast(t("Link template deleted successfully"));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Link Templates")}
        sub={t("Manage URL templates for client custom fields")}
        actions={<Button variant="primary" onClick={openNew}>{t("Create Link Template")}</Button>}
      />
      <Card>
        <DataTable<LinkTemplate>
          id="link-templates"
          load={(params) => api.get<Page<LinkTemplate>>(templatesApi, params)}
          columns={[
            {
              id: "name",
              label: t("Name"),
              sort: true,
              render: (template) => (
                <div>
                  <Data>
                    <strong>{template.name}</strong>
                  </Data>
                  {template.description && (
                    <div className="muted">
                      <Data>{template.description}</Data>
                    </div>
                  )}
                </div>
              ),
            },
            {
              id: "url_template",
              label: t("URL Template"),
              render: (template) => (
                <Data>
                  <code style={{ overflowWrap: "anywhere" }}>{template.url_template}</code>
                </Data>
              ),
            },
            {
              id: "field_key",
              label: t("Field Key"),
              sort: true,
              render: (template) => (
                <Data>
                  <code style={{ whiteSpace: "nowrap" }}>{template.field_key}</code>
                </Data>
              ),
            },
            {
              id: "icon",
              label: t("Icon"),
              render: (template) =>
                template.icon ? <Data><span style={{ whiteSpace: "nowrap" }}>{template.icon}</span></Data> : <span className="muted">{t("None")}</span>,
            },
            {
              id: "order",
              label: t("Order"),
              sort: true,
              end: true,
              render: (template) => <Num value={template.order} />,
            },
            {
              id: "is_active",
              label: t("Status"),
              render: (template) => (
                <Badge tone={template.is_active ? "good" : "neutral"}>
                  {template.is_active ? t("Active") : t("Inactive")}
                </Badge>
              ),
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (template) => (
                <span className="row" style={{ flexWrap: "nowrap", whiteSpace: "nowrap" }}>
                  <Button
                    small
                    onClick={() => openEdit(template)}
                    aria-label={t("Edit {name}", { name: template.name })}
                  >
                    {t("Edit")}
                  </Button>
                  <Button
                    small
                    variant="danger"
                    onClick={() => setDeleting(template)}
                    aria-label={t("Delete {name}", { name: template.name })}
                  >
                    {t("Delete")}
                  </Button>
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No Link Templates Yet"),
            text: t("Create URL templates to turn custom field values into quick links."),
            action: <Button variant="primary" onClick={openNew}>{t("Create Link Template")}</Button>,
          }}
        />
      </Card>
      <Card title={t("How Link Templates Work")}>
        <Stack gap="small">
          <p>
            {t(
              "Link templates allow you to create quick links to external systems (like ERP systems) using values from client custom fields.",
            )}
          </p>
          <p>
            {t(
              "URL template format: use {value} or %value% as a placeholder for the custom field value.",
            )}
          </p>
          <p>
            {t(
              'Example: create a custom field called "debtor_number" on a client, then a link template with URL https://erp.example.com/customer/{value} and field key "debtor_number". When viewing the client, a link opens the ERP system with the correct customer ID.',
            )}
          </p>
        </Stack>
      </Card>
      <Dialog
        open={formOpen}
        title={editing ? t("Edit Link Template") : t("Create Link Template")}
        onClose={() => setFormOpen(false)}
      >
        <Form
          key={editing ? editing.id : "new"}
          fields={[
            {
              name: "name",
              label: t("Template Name"),
              type: "text",
              required: true,
              placeholder: t("e.g., ERP System Link"),
              help: t("A descriptive name for this link template"),
            },
            {
              name: "description",
              label: t("Description"),
              type: "textarea",
              placeholder: t("Optional description"),
            },
            {
              name: "url_template",
              label: t("URL Template"),
              type: "text",
              required: true,
              placeholder: t("https://example.com/customer/%value%"),
              help: t("URL with {value} or %value% placeholder."),
            },
            {
              name: "field_key",
              label: t("Field Key"),
              type: "text",
              required: true,
              placeholder: t("e.g., debtor_number"),
              help: t("The key in the client custom_fields JSON to use"),
            },
            {
              name: "icon",
              label: t("Icon"),
              type: "text",
              placeholder: t("fas fa-link"),
              help: t("Icon class, for example fas fa-link"),
            },
            { name: "order", label: t("Display Order"), type: "number", help: t("Lower numbers appear first") },
            { name: "is_active", label: t("Active"), type: "switch", help: t("Only active templates are shown on client pages") },
          ]}
          values={
            editing
              ? {
                  name: editing.name,
                  description: editing.description ?? "",
                  url_template: editing.url_template,
                  field_key: editing.field_key,
                  icon: editing.icon ?? "",
                  order: editing.order,
                  is_active: editing.is_active,
                }
              : {
                  name: "",
                  description: "",
                  url_template: "",
                  field_key: "",
                  icon: "fas fa-external-link-alt",
                  order: 0,
                  is_active: true,
                }
          }
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={() => setFormOpen(false)}
          onSubmit={save}
        />
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Link Template")}
        lost={t("Are you sure you want to delete this link template?")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
