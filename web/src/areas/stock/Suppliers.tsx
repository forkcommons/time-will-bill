import { api, Card, DataTable, LinkButton, PageHead, Stack, t, useCan, type Page } from "../../kit";
import { ActiveBadge, Name, StockNav, suppliersApi } from "./parts.tsx";
import type { Supplier } from "./types/index.ts";

export default function SuppliersPage() {
  const can = useCan();
  return (
    <Stack gap="large">
      <PageHead
        title={t("Suppliers")}
        sub={t("Manage suppliers and vendors")}
        back={{ to: "/inventory", label: t("Stock Items") }}
        actions={can("manage_suppliers") ? <LinkButton to="/inventory/suppliers/new" variant="primary">{t("Create Supplier")}</LinkButton> : undefined}
      />
      <StockNav />
      <Card>
        <DataTable<Supplier>
          id="suppliers"
          load={(params) => api.get<Page<Supplier>>(suppliersApi, params)}
          rowLink={(s) => `/inventory/suppliers/${s.id}`}
          filters={[{ name: "active", label: t("Status"), options: [{ value: "false", label: t("Include inactive") }] }]}
          columns={[
            { id: "code", label: t("Code"), sort: true, render: (s) => <Name>{s.code}</Name> },
            { id: "name", label: t("Name"), sort: true, render: (s) => <Name>{s.name}</Name> },
            { id: "contact_person", label: t("Contact Person"), render: (s) => <Name>{s.contact_person}</Name> },
            { id: "email", label: t("Email"), render: (s) => <Name>{s.email}</Name> },
            { id: "phone", label: t("Phone"), render: (s) => <Name>{s.phone}</Name> },
            { id: "is_active", label: t("Status"), render: (s) => <ActiveBadge active={s.is_active} /> },
          ]}
          empty={{
            title: t("No Suppliers Yet"),
            text: t("Add suppliers to link purchase orders and receiving."),
            action: can("manage_suppliers") ? <LinkButton to="/inventory/suppliers/new" variant="primary">{t("Create Supplier")}</LinkButton> : undefined,
          }}
        />
      </Card>
    </Stack>
  );
}
