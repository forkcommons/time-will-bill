import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { transfersApi, useChoices } from "./parts.tsx";

export default function TransferNewPage() {
  const choices = useChoices();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  if (choices.isPending) return <Loading />;
  const items = (choices.data?.items ?? []).filter((i) => i.is_trackable).map((i) => ({ value: String(i.id), label: `${i.sku} - ${i.name}` }));
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));

  const onSubmit = async (values: Values) => {
    const reply = await api.post<{ message: string }>(transfersApi, {
      stock_item_id: Number(values.stock_item_id),
      from_warehouse_id: Number(values.from_warehouse_id),
      to_warehouse_id: Number(values.to_warehouse_id),
      quantity: values.quantity,
      location: values.location || null,
      notes: values.notes || null,
    });
    await client.invalidateQueries({ queryKey: ["stock"] });
    toast(t(reply.message));
    await navigate("/inventory/transfers");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("New Stock Transfer")}
        sub={t("Transfer stock between warehouses")}
        back={{ to: "/inventory/transfers", label: t("Transfers") }}
      />
      <Card>
        <Form
          fields={[
            { name: "stock_item_id", label: t("Stock Item"), type: "choice", required: true, options: items, placeholder: t("Select Item") },
            { name: "from_warehouse_id", label: t("From Warehouse"), type: "choice", required: true, options: warehouses, placeholder: t("Select Source Warehouse") },
            { name: "to_warehouse_id", label: t("To Warehouse"), type: "choice", required: true, options: warehouses, placeholder: t("Select Destination Warehouse") },
            { name: "quantity", label: t("Quantity"), type: "number", required: true },
            { name: "location", label: t("Location"), type: "text", placeholder: t("Optional location in the destination warehouse") },
            { name: "notes", label: t("Notes"), type: "textarea", placeholder: t("Optional notes about this transfer") },
          ]}
          submitLabel={t("Create Transfer")}
          onCancel={() => void navigate("/inventory/transfers")}
          onSubmit={onSubmit}
        />
      </Card>
    </Stack>
  );
}
