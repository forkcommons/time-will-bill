import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { useChoices } from "./parts.tsx";

export default function AdjustmentNewPage() {
  const choices = useChoices();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  if (choices.isPending) return <Loading />;
  const items = (choices.data?.items ?? []).map((i) => ({ value: String(i.id), label: `${i.sku} - ${i.name}` }));
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));

  const onSubmit = async (values: Values) => {
    const reply = await api.post<{ message: string }>("/api/v1/inventory/adjustments", {
      stock_item_id: Number(values.stock_item_id),
      warehouse_id: Number(values.warehouse_id),
      quantity: values.quantity,
      location: values.location || null,
      reason: values.reason,
      notes: values.notes || null,
    });
    await client.invalidateQueries({ queryKey: ["stock"] });
    toast(t(reply.message));
    await navigate("/inventory/adjustments");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("New Stock Adjustment")}
        sub={t("Record stock adjustment or correction")}
        back={{ to: "/inventory/adjustments", label: t("Adjustments") }}
      />
      <Card>
        <Form
          fields={[
            { name: "stock_item_id", label: t("Stock Item"), type: "choice", required: true, options: items, placeholder: t("Select Item") },
            { name: "warehouse_id", label: t("Warehouse"), type: "choice", required: true, options: warehouses, placeholder: t("Select Warehouse") },
            {
              name: "quantity",
              label: t("Adjustment Quantity"),
              type: "number",
              required: true,
              help: t("Use positive values to increase stock, negative values to decrease"),
            },
            { name: "location", label: t("Bin / Location"), type: "text", maxLength: 100, placeholder: t("e.g., Aisle 3 / Shelf B"), help: t("Optional. Updates the warehouse stock location for this item.") },
            { name: "reason", label: t("Reason"), type: "text", required: true, placeholder: t("e.g., Physical count correction, Damage, Found items") },
            { name: "notes", label: t("Notes"), type: "textarea", placeholder: t("Additional details about this adjustment") },
          ]}
          submitLabel={t("Record Adjustment")}
          onCancel={() => void navigate("/inventory/adjustments")}
          onSubmit={onSubmit}
        />
      </Card>
    </Stack>
  );
}
