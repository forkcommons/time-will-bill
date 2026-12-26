import { api, Card, DataTable, LinkButton, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { ActiveBadge, Name, StockNav, warehousesApi } from "./parts.tsx";
import type { Warehouse } from "./types/index.ts";

export default function WarehousesPage() {
  const can = useCan();
  return (
    <Stack gap="large">
      <PageHead
        title={t("Warehouses")}
        sub={t("Manage warehouse locations")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={can("manage_warehouses") ? <LinkButton to="/inventory/warehouses/new" variant="primary">{t("Create Warehouse")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        <DataTable<Warehouse>
          id="warehouses"
          load={(params) => api.get<Page<Warehouse>>(warehousesApi, params)}
          rowLink={(w) => `/inventory/warehouses/${w.id}`}
          filters={[{ name: "active", label: t("Status"), options: [{ value: "false", label: t("All") }] }]}
          columns={[
            { id: "code", label: t("Code"), sort: true, render: (w) => <Name>{w.code}</Name> },
            { id: "name", label: t("Name"), sort: true, render: (w) => <Name>{w.name}</Name> },
            { id: "contact_person", label: t("Contact Person"), render: (w) => <Name>{w.contact_person}</Name> },
            { id: "contact_email", label: t("Contact Email"), render: (w) => <Name>{w.contact_email}</Name> },
            { id: "is_active", label: t("Status"), render: (w) => <ActiveBadge active={w.is_active} /> },
          ]}
          empty={{
            title: t("No Warehouses Yet"),
            text: t("Add warehouse locations to organize stock and fulfillment."),
            action: can("manage_warehouses") ? <LinkButton to="/inventory/warehouses/new" variant="primary">{t("Create Warehouse")}</LinkButton> : undefined,
          }}
        />
      </Card>
    </Stack>
  );
}
