import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { warehousesApi } from "./parts.tsx";
import type { Warehouse } from "./types/index.ts";

export default function WarehouseFormPage() {
  const params = useParams();
  const editing = params.id !== undefined;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["stock", "warehouse", params.id],
    queryFn: () => api.get<{ warehouse: Warehouse }>(`${warehousesApi}/${params.id}`),
    enabled: editing,
  });
  if (editing && query.isPending) return <Loading />;
  const warehouse = query.data?.warehouse;

  const onSubmit = async (values: Values) => {
    const reply = editing
      ? await api.put<{ warehouse: { id: number } }>(`${warehousesApi}/${params.id}`, values)
      : await api.post<{ warehouse: { id: number } }>(warehousesApi, values);
    await client.invalidateQueries({ queryKey: ["stock"] });
    toast(editing ? t("Warehouse updated successfully.") : t("Warehouse created successfully."));
    await navigate(`/inventory/warehouses/${reply.warehouse.id}`);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Warehouse") : t("New Warehouse")}
        sub={editing ? t("Edit warehouse") : t("Create or edit warehouse")}
        back={{ to: editing ? `/inventory/warehouses/${params.id}` : "/inventory/warehouses", label: t("Warehouses") }}
      />
      <Card>
        <Form
          fields={[
            { name: "code", label: t("Warehouse Code"), type: "text", required: true, help: t("Unique code for this warehouse (e.g., WH-001)") },
            { name: "name", label: t("Name"), type: "text", required: true },
            { name: "address", label: t("Address"), type: "textarea" },
            { name: "contact_person", label: t("Contact Person"), type: "text" },
            { name: "contact_email", label: t("Contact Email"), type: "text" },
            { name: "contact_phone", label: t("Contact Phone"), type: "text" },
            { name: "notes", label: t("Notes"), type: "textarea" },
            { name: "is_active", label: t("Active"), type: "switch" },
          ]}
          values={warehouse ? { ...warehouse } : { is_active: true }}
          submitLabel={t("Save")}
          onCancel={() => void navigate(editing ? `/inventory/warehouses/${params.id}` : "/inventory/warehouses")}
          onSubmit={onSubmit}
        />
      </Card>
    </Stack>
  );
}
