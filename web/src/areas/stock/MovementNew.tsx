import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Form, Loading, PageHead, Stack, t, useToast, type Field, type Values } from "../../kit";
import { movementTypes, movementsApi, useChoices } from "./parts.tsx";

export default function MovementNewPage() {
  const choices = useChoices();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  if (choices.isPending) return <Loading />;
  const items = (choices.data?.items ?? []).map((i) => ({ value: String(i.id), label: `${i.sku} - ${i.name}` }));
  const warehouses = (choices.data?.warehouses ?? []).map((w) => ({ value: String(w.id), label: `${w.code} - ${w.name}` }));
  const type = (values: Values) => String(values.movement_type ?? "");
  const devalues = (values: Values) => type(values) === "devaluation" || ((type(values) === "return" || type(values) === "waste") && Boolean(values.devalue_enabled));

  const fields: Field[] = [
    {
      name: "movement_type",
      label: t("Movement Type"),
      type: "choice",
      required: true,
      options: movementTypes().filter((m) => !["adjustment", "transfer"].includes(m.value)),
    },
    { name: "stock_item_id", label: t("Stock Item"), type: "choice", required: true, options: items, placeholder: t("Select Item") },
    { name: "warehouse_id", label: t("Warehouse"), type: "choice", required: true, options: warehouses, placeholder: t("Select Warehouse") },
    {
      name: "quantity",
      label: t("Quantity"),
      type: "number",
      required: true,
      help: t("Use positive values for additions, negative for removals"),
    },
    { name: "devalue_enabled", label: t("Apply devaluation"), type: "switch", showIf: (v) => type(v) === "return" || type(v) === "waste" },
    {
      name: "devalue_method",
      label: t("Method"),
      type: "choice",
      required: true,
      options: [
        { value: "percent", label: t("Percent off default cost") },
        { value: "fixed", label: t("Fixed new unit cost") },
      ],
      showIf: devalues,
    },
    {
      name: "devalue_percent",
      label: t("Percent"),
      type: "number",
      help: t("Example: 30 = reduce cost by 30%"),
      showIf: (v) => devalues(v) && (v.devalue_method ?? "percent") === "percent",
    },
    {
      name: "devalue_unit_cost",
      label: t("New Unit Cost"),
      type: "money",
      showIf: (v) => devalues(v) && v.devalue_method === "fixed",
    },
    { name: "reason", label: t("Reason"), type: "text" },
    { name: "notes", label: t("Notes"), type: "textarea" },
  ];

  const onSubmit = async (values: Values) => {
    const body: Values = {
      movement_type: values.movement_type,
      stock_item_id: Number(values.stock_item_id),
      warehouse_id: Number(values.warehouse_id),
      quantity: values.quantity,
      reason: values.reason || null,
      notes: values.notes || null,
    };
    if (values.movement_type === "devaluation" || values.devalue_enabled) {
      body.devalue_enabled = Boolean(values.devalue_enabled) || values.movement_type === "devaluation";
      body.devalue_method = values.devalue_method || "percent";
      body.devalue_percent = values.devalue_percent === "" ? null : values.devalue_percent;
      body.devalue_unit_cost = values.devalue_unit_cost === "" ? null : values.devalue_unit_cost;
    }
    const reply = await api.post<{ message: string }>(movementsApi, body);
    await client.invalidateQueries({ queryKey: ["stock"] });
    toast(t(reply.message));
    await navigate("/inventory/movements");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Record Stock Movement")}
        sub={t("Record inventory adjustment or movement")}
        back={{ to: "/inventory/movements", label: t("Stock Movements") }}
      />
      <Card>
        <Form
          fields={fields}
          values={{ movement_type: "purchase", devalue_method: "percent", devalue_enabled: false }}
          submitLabel={t("Record Movement")}
          onCancel={() => void navigate("/inventory/movements")}
          onSubmit={onSubmit}
        />
      </Card>
      <p className="muted">
        {t("For transfers use")} <a href="/inventory/transfers/new">{t("Transfers")}</a>; {t("for adjustments use")} <a href="/inventory/adjustments/new">{t("Adjustments")}</a>.
      </p>
    </Stack>
  );
}
