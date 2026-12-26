import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { currencyChoices, suppliersApi } from "./parts.tsx";
import type { Supplier } from "./types/index.ts";

export default function SupplierFormPage() {
  const params = useParams();
  const editing = params.id !== undefined;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["stock", "supplier", params.id],
    queryFn: () => api.get<{ supplier: Supplier }>(`${suppliersApi}/${params.id}`),
    enabled: editing,
  });
  if (editing && query.isPending) return <Loading />;
  const supplier = query.data?.supplier;
  const currencies = currencyChoices(supplier?.currency_code ?? "EUR");

  const onSubmit = async (values: Values) => {
    const body: Values = { ...values };
    const reply = editing
      ? await api.put<{ supplier: { id: number } }>(`${suppliersApi}/${params.id}`, body)
      : await api.post<{ supplier: { id: number } }>(suppliersApi, body);
    await client.invalidateQueries({ queryKey: ["stock"] });
    toast(editing ? t("Supplier updated successfully.") : t("Supplier created successfully."));
    await navigate(`/inventory/suppliers/${reply.supplier.id}`);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Supplier") : t("New Supplier")}
        sub={editing ? t("Edit supplier") : t("Create or edit supplier")}
        back={{ to: editing ? `/inventory/suppliers/${params.id}` : "/inventory/suppliers", label: t("Suppliers") }}
      />
      <Card>
        <Form
          fields={[
            { name: "code", label: t("Supplier Code"), type: "text", required: true, help: t("Unique code for this supplier (e.g., SUP-001)") },
            { name: "name", label: t("Name"), type: "text", required: true },
            { name: "description", label: t("Description"), type: "textarea" },
            { name: "contact_person", label: t("Contact Person"), type: "text" },
            { name: "email", label: t("Email"), type: "text" },
            { name: "phone", label: t("Phone"), type: "text" },
            { name: "address", label: t("Address"), type: "textarea" },
            { name: "website", label: t("Website"), type: "text" },
            { name: "tax_id", label: t("Tax ID"), type: "text" },
            { name: "payment_terms", label: t("Payment Terms"), type: "text", placeholder: t("e.g., Net 30, Net 60") },
            { name: "currency_code", label: t("Currency"), type: "choice", required: true, options: currencies },
            { name: "notes", label: t("Notes"), type: "textarea" },
            { name: "is_active", label: t("Active"), type: "switch" },
          ]}
          values={supplier ? { ...supplier } : { currency_code: "EUR", is_active: true }}
          submitLabel={t("Save")}
          onCancel={() => void navigate(editing ? `/inventory/suppliers/${params.id}` : "/inventory/suppliers")}
          onSubmit={onSubmit}
        />
      </Card>
    </Stack>
  );
}
