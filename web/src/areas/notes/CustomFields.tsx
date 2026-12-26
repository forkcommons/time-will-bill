import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  DataTable,
  Data,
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
import { definitionsApi, entityTypeLabel, entityTypes } from "./parts.tsx";
import type { Definition, DefinitionInput } from "./types/index.ts";

export default function CustomFieldsPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<Definition | null>(null);
  const [deleting, setDeleting] = useState<Definition | null>(null);

  const openNew = () => {
    setEditing(null);
    setFormOpen(true);
  };
  const openEdit = (definition: Definition) => {
    setEditing(definition);
    setFormOpen(true);
  };

  const save = async (values: Values) => {
    const order = Number(values.order || 0);
    if (!Number.isInteger(order) || order < 0) {
      const text = t("Please enter a whole number, zero or higher.");
      throw new ApiError(422, text, "", { order: text });
    }
    const input: DefinitionInput = {
      field_key: String(values.field_key ?? ""),
      label: String(values.label ?? ""),
      entity_type: String(values.entity_type ?? "client"),
      description: String(values.description ?? ""),
      is_mandatory: Boolean(values.is_mandatory),
      is_active: Boolean(values.is_active),
      order,
    };
    if (editing) {
      await api.put(`${definitionsApi}/${editing.id}`, input);
      toast(t("Custom field definition updated successfully"));
    } else {
      await api.post(definitionsApi, input);
      toast(t("Custom field definition created successfully"));
    }
    await client.invalidateQueries({ queryKey: ["custom-fields"] });
    setFormOpen(false);
  };

  const remove = async () => {
    if (!deleting) return;
    await api.del(`${definitionsApi}/${deleting.id}`);
    await client.invalidateQueries({ queryKey: ["custom-fields"] });
    toast(t("Custom field definition deleted successfully"));
  };

  const lost = deleting
    ? deleting.client_count > 0
      ? t(
          "Warning: {count} client(s) have a value for this custom field. Deleting this field definition will remove the field value from all {count} client(s).",
          { count: deleting.client_count },
        )
      : t("Are you sure you want to delete this custom field definition?")
    : "";

  return (
    <Stack gap="large">
      <PageHead
        title={t("Custom Field Definitions")}
        sub={t("Manage global custom field definitions for clients")}
        actions={<Button variant="primary" onClick={openNew}>{t("Create Custom Field")}</Button>}
      />
      <Card>
        <DataTable<Definition>
          id="custom-fields"
          load={(params) => api.get<Page<Definition>>(definitionsApi, params)}
          columns={[
            {
              id: "field_key",
              label: t("Field Key"),
              sort: true,
              render: (definition) => (
                <Data>
                  <code style={{ whiteSpace: "nowrap" }}>{definition.field_key}</code>
                </Data>
              ),
            },
            {
              id: "label",
              label: t("Label"),
              sort: true,
              render: (definition) => (
                <div>
                  <Data>
                    <strong>{definition.label}</strong>
                  </Data>
                  {definition.description && (
                    <div className="muted">
                      <Data>{definition.description}</Data>
                    </div>
                  )}
                </div>
              ),
            },
            {
              id: "entity_type",
              label: t("Applies to"),
              sort: true,
              render: (definition) => entityTypeLabel(definition.entity_type),
            },
            {
              id: "is_mandatory",
              label: t("Mandatory"),
              render: (definition) => (
                <Badge tone={definition.is_mandatory ? "warn" : "neutral"}>
                  {definition.is_mandatory ? t("Required") : t("Optional")}
                </Badge>
              ),
            },
            {
              id: "order",
              label: t("Order"),
              sort: true,
              end: true,
              render: (definition) => <Num value={definition.order} />,
            },
            {
              id: "is_active",
              label: t("Status"),
              render: (definition) => (
                <Badge tone={definition.is_active ? "good" : "neutral"}>
                  {definition.is_active ? t("Active") : t("Inactive")}
                </Badge>
              ),
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (definition) => (
                <span className="row" style={{ flexWrap: "nowrap", whiteSpace: "nowrap" }}>
                  <Button
                    small
                    onClick={() => openEdit(definition)}
                    aria-label={t("Edit {name}", { name: definition.label })}
                  >
                    {t("Edit")}
                  </Button>
                  <Button
                    small
                    variant="danger"
                    onClick={() => setDeleting(definition)}
                    aria-label={t("Delete {name}", { name: definition.label })}
                  >
                    {t("Delete")}
                  </Button>
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No Custom Fields Yet"),
            text: t("Define global custom fields once and reuse them on every client."),
            action: <Button variant="primary" onClick={openNew}>{t("Create Custom Field")}</Button>,
          }}
        />
      </Card>
      <Card title={t("How Custom Field Definitions Work")}>
        <Stack gap="small">
          <p>
            {t(
              "Custom field definitions allow you to create global fields that can be used across all clients. This eliminates the need to recreate the same custom fields for each client.",
            )}
          </p>
          <ul>
            <li>{t("Define custom fields once and use them for all clients")}</li>
            <li>{t("Mark fields as mandatory to ensure they are always filled")}</li>
            <li>{t("Control field order and visibility")}</li>
            <li>{t("Link templates can be assigned to make field values clickable")}</li>
          </ul>
          <p>
            {t(
              'Example: create a field definition with key "debtor_number" and label "Debtor Number", mark it as mandatory if required, and it will appear when creating or editing a client. Create a link template to make the value clickable.',
            )}
          </p>
        </Stack>
      </Card>
      <Dialog
        open={formOpen}
        title={editing ? t("Edit Custom Field Definition") : t("Create Custom Field Definition")}
        onClose={() => setFormOpen(false)}
      >
        <Form
          key={editing ? editing.id : "new"}
          fields={[
            {
              name: "field_key",
              label: t("Field Key"),
              type: "text",
              required: true,
              placeholder: t("e.g., debtor_number"),
              help: t("Unique identifier for this field (letters, numbers, and underscores only)."),
            },
            { name: "entity_type", label: t("Applies to"), type: "choice", required: true, options: entityTypes() },
            {
              name: "label",
              label: t("Label"),
              type: "text",
              required: true,
              placeholder: t("e.g., Debtor Number"),
              help: t("Display name shown on forms for the selected entity"),
            },
            {
              name: "description",
              label: t("Description"),
              type: "textarea",
              placeholder: t("Optional help text for this field"),
            },
            { name: "order", label: t("Display Order"), type: "number", help: t("Lower numbers appear first") },
            {
              name: "is_mandatory",
              label: t("Mandatory"),
              type: "switch",
              help: t("Required field - clients must fill this in"),
            },
            { name: "is_active", label: t("Active"), type: "switch", help: t("Only active fields are shown in client forms") },
          ]}
          values={
            editing
              ? {
                  field_key: editing.field_key,
                  entity_type: editing.entity_type,
                  label: editing.label,
                  description: editing.description ?? "",
                  order: editing.order,
                  is_mandatory: editing.is_mandatory,
                  is_active: editing.is_active,
                }
              : {
                  field_key: "",
                  entity_type: "client",
                  label: "",
                  description: "",
                  order: 0,
                  is_mandatory: false,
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
        title={t("Delete Custom Field")}
        lost={lost}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
