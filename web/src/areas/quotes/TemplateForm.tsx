import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api, Button, Card, Dialog, Form, Money, Num, PageHead, Stack, t, useToast, type Field, type Values,
} from "../../kit";
import { templatesApi } from "./parts.tsx";
import type { QuoteTemplate, QuoteTemplateItem } from "./types/index.ts";

interface ItemDraft {
  key: number;
  description: string;
  quantity: string;
  unit_price: string;
  unit: string;
}

export default function QuoteTemplateCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [items, setItems] = useState<ItemDraft[]>([]);
  const [adding, setAdding] = useState(false);
  const [nextKey, setNextKey] = useState(1);

  const fields: Field[] = [
    { name: "name", label: t("Template Name"), type: "text", required: true, placeholder: t("e.g., Standard consulting quote") },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Optional notes about when to use this template") },
    { name: "default_currency_code", label: t("Currency"), type: "text", maxLength: 3 },
    { name: "default_tax_rate", label: t("Tax Rate (%)"), type: "number" },
    { name: "default_valid_until_days", label: t("Valid Until (days)"), type: "number" },
    { name: "default_payment_terms", label: t("Payment Terms"), type: "text", placeholder: t("e.g., Net 30") },
    { name: "default_terms", label: t("Terms and Conditions"), type: "textarea" },
    { name: "default_approval_level", label: t("Approval Level"), type: "number" },
    { name: "default_requires_approval", label: t("Requires approval"), type: "switch" },
    { name: "is_public", label: t("Make template public"), type: "switch" },
  ];

  const itemFields: Field[] = [
    { name: "description", label: t("Description"), type: "text", required: true },
    { name: "quantity", label: t("Qty"), type: "number" },
    { name: "unit_price", label: t("Price"), type: "number" },
    { name: "unit", label: t("Unit"), type: "text" },
  ];

  const addItem = (values: Values) => {
    setItems((old) => [
      ...old,
      {
        key: nextKey,
        description: String(values.description ?? ""),
        quantity: String(values.quantity ?? "1") || "1",
        unit_price: String(values.unit_price ?? "0") || "0",
        unit: String(values.unit ?? ""),
      },
    ]);
    setNextKey((k) => k + 1);
    setAdding(false);
  };

  const save = async (values: Values) => {
    const default_items: QuoteTemplateItem[] = items.map((item) => ({
      description: item.description,
      quantity: Number(item.quantity) || 1,
      unit_price: Number(item.unit_price) || 0,
      unit: item.unit || null,
    }));
    await api.post<{ template: QuoteTemplate }>(templatesApi, { ...values, default_items });
    await client.invalidateQueries({ queryKey: ["quotes", "templates"] });
    toast(t("Template created successfully"));
    await navigate("/quotes/templates");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Create Quote Template")}
        sub={t("Define reusable defaults for new quotes")}
        back={{ to: "/quotes/templates", label: t("Quote Templates") }}
      />
      <Card title={t("Default Items")} actions={<Button small onClick={() => setAdding(true)}>{t("Add Item")}</Button>}>
        <Stack>
          {items.length === 0 && <p className="muted">{t("No items yet. Add the first one.")}</p>}
          {items.length > 0 && (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Description")}</th>
                    <th scope="col" className="end">{t("Qty")}</th>
                    <th scope="col" className="end">{t("Price")}</th>
                    <th scope="col">{t("Unit")}</th>
                    <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                  </tr>
                </thead>
                <tbody>
                  {items.map((item, index) => (
                    <tr key={item.key}>
                      <td data-label={t("Description")} data-raw="">{item.description}</td>
                      <td data-label={t("Qty")} className="end"><Num value={item.quantity} /></td>
                      <td data-label={t("Price")} className="end"><Money value={Number(item.unit_price) || 0} rate /></td>
                      <td data-label={t("Unit")} data-raw="">{item.unit || "—"}</td>
                      <td data-label={t("Actions")}>
                        <Button small variant="danger" onClick={() => setItems((old) => old.filter((_, i) => i !== index))}>{t("Remove")}</Button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Stack>
      </Card>
      <Form
        fields={fields}
        values={{ default_currency_code: "EUR", default_tax_rate: 0, default_valid_until_days: 30, default_approval_level: 1, default_requires_approval: false, is_public: false }}
        submitLabel={t("Create Template")}
        cancelLabel={t("Cancel")}
        onCancel={() => void navigate("/quotes/templates")}
        onSubmit={save}
      />
      <Dialog title={t("Add Item")} open={adding} onClose={() => setAdding(false)}>
        {adding && (
          <Form
            fields={itemFields}
            values={{ quantity: 1, unit_price: 0 }}
            submitLabel={t("Add Item")}
            cancelLabel={t("Cancel")}
            onCancel={() => setAdding(false)}
            onSubmit={addItem}
            noGuard
          />
        )}
      </Dialog>
    </Stack>
  );
}
