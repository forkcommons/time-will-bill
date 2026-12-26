import { useQuery } from "@tanstack/react-query";
import { api, Badge, Card, DataTable, LinkButton, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { clientsApi, StatusBadge, statusOptions } from "./parts.tsx";
import type { Client, CustomFieldsReply, CustomFieldDef } from "./types/index.ts";

async function bulkStatus(ids: (string | number)[], status: "active" | "inactive") {
  await api.post(`${clientsApi}/bulk-status-change`, { client_ids: ids.map(Number), new_status: status });
}

export default function ClientList() {
  const can = useCan();
  const defs = useQuery({
    queryKey: ["clients", "custom-fields"],
    queryFn: () => api.get<CustomFieldsReply>(`${clientsApi}/custom-fields`),
  });
  const customColumns = (defs.data?.custom_fields ?? []).map((def: CustomFieldDef) => ({
    id: `custom_field_${def.field_key}`,
    label: def.label,
    render: (client: Client) => <span data-raw="">{client.custom_fields[def.field_key] ?? "—"}</span>,
  }));
  const actions = can("edit_all_clients") || can("edit_clients") || can("edit_own_clients")
    ? [
        { label: t("Mark as Active"), run: (ids: (string | number)[]) => bulkStatus(ids, "active") },
        { label: t("Mark as Inactive"), run: (ids: (string | number)[]) => bulkStatus(ids, "inactive") },
        ...(can("delete_all_clients") || can("delete_clients") || can("delete_own_clients")
          ? [{ label: t("Delete"), run: (ids: (string | number)[]) => api.post(`${clientsApi}/bulk-delete`, { client_ids: ids.map(Number) }), confirm: t("Clients with projects or invoices are skipped.") }]
          : []),
      ]
    : undefined;
  const canCreate = can("create_clients");
  return (
    <Stack gap="large">
      <PageHead
        title={t("Clients")}
        sub={t("Manage your clients here")}
        actions={canCreate ? <LinkButton to="/clients/new" variant="primary">{t("Create Client")}</LinkButton> : undefined}
      />
      <Card>
        <DataTable<Client>
          id="clients"
          load={(params) => api.get<Page<Client>>(clientsApi, params)}
          filters={[{ name: "status", label: t("Status"), options: statusOptions() }]}
          rowLink={(client) => `/clients/${client.id}`}
          actions={actions}
          exports={[{ label: t("CSV"), path: `${clientsApi}/export.csv` }]}
          columns={[
            {
              id: "name",
              label: t("Name"),
              sort: true,
              render: (client) => (
                <>
                  <span data-raw="">{client.name}</span>
                  {!client.billable && <> <Badge tone="warn">{t("Non-billable")}</Badge></>}
                </>
              ),
            },
            { id: "contact_person", label: t("Contact Person"), sort: true, render: (client) => <span data-raw="">{client.contact_person ?? "—"}</span> },
            { id: "email", label: t("Email"), sort: true, render: (client) => <span data-raw="">{client.email ?? "—"}</span> },
            { id: "status", label: t("Status"), sort: true, render: (client) => <StatusBadge status={client.status} /> },
            {
              id: "projects",
              label: t("Projects"),
              end: true,
              render: (client) => <span className="num" data-fmt="">{client.active_projects}/{client.total_projects}</span>,
            },
            {
              id: "portal",
              label: t("Portal"),
              render: (client) =>
                client.portal_enabled ? <Badge tone="info">{t("Enabled")}</Badge> : <Badge>{t("Disabled")}</Badge>,
            },
            ...customColumns,
          ]}
          empty={{
            title: t("No clients yet"),
            text: t("Clients help you organize your projects and manage relationships. Create your first client to get started!"),
            action: canCreate ? <LinkButton to="/clients/new" variant="primary">{t("Create Client")}</LinkButton> : undefined,
          }}
        />
      </Card>
    </Stack>
  );
}
