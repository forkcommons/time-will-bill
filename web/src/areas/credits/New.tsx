import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, ApiError, Card, Form, PageHead, t, useToast, type Field, type Values } from "../../kit";
import { creditsApi, kinds } from "./parts.tsx";
import type { CreditNoteView } from "./types/index.ts";

interface InvoiceRow {
  id: number;
  invoice_number: string;
  printed_number?: string | null;
  client_name: string;
  status: string;
  outstanding?: number | string | null;
  currency_code?: string;
}

export default function CreditNoteNew() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const invoices = useQuery({
    queryKey: ["credits", "invoices"],
    queryFn: async () => {
      const reply = await api.get<{ invoices?: InvoiceRow[]; items?: InvoiceRow[] }>("/api/v1/invoices", { per_page: 100 });
      return reply.invoices ?? reply.items ?? [];
    },
  });
  const choices = (invoices.data ?? [])
    .filter((invoice) => invoice.status !== "draft" && invoice.status !== "cancelled")
    .map((invoice) => ({
      value: invoice.id,
      label: `${invoice.printed_number || invoice.invoice_number} - ${invoice.client_name} (${t("Outstanding")}: ${invoice.outstanding ?? 0} ${invoice.currency_code ?? ""})`,
    }));
  const fields: Field[] = [
    {
      name: "invoice_id",
      label: t("Invoice"),
      type: "choice",
      required: true,
      options: choices,
      help: t("Choose the bill the credit note is written against."),
    },
    { name: "kind", label: t("Kind of credit"), type: "choice", required: true, options: kinds(), help: t("A full credit cancels the bill.") },
    {
      name: "amount",
      label: t("Amount"),
      type: "money",
      help: t("The amount to credit, tax included (no extra tax is added)."),
      showIf: (values) => values.kind === "amount",
    },
    { name: "description", label: t("Line description"), type: "text", showIf: (values) => values.kind === "amount" },
    { name: "reason", label: t("Reason"), type: "textarea", help: t("Why this credit note is written.") },
  ];
  const submit = async (values: Values) => {
    const kind = String(values.kind ?? "full");
    if (kind === "amount" && !values.amount) {
      const problem = t("Enter an amount.");
      throw new ApiError(422, problem, "", { amount: problem });
    }
    const reply = await api.post<{ credit_note: CreditNoteView }>(creditsApi, {
      invoice_id: Number(values.invoice_id),
      kind,
      amount: kind === "amount" ? values.amount : null,
      description: kind === "amount" ? values.description : null,
      reason: values.reason,
      auto_issue: kind === "full",
    });
    await client.invalidateQueries({ queryKey: ["credits"] });
    toast(t("Credit note {number} created", { number: reply.credit_note.credit_number }));
    await navigate(`/credit-notes/${reply.credit_note.id}`);
  };
  return (
    <>
      <PageHead
        title={t("New Credit Note")}
        sub={t("Credit a bill in full, or credit an amount")}
        back={{ to: "/credit-notes", label: t("Credit Notes") }}
      />
      <Card>
        <Form
          fields={fields}
          values={{ kind: "full" }}
          submitLabel={t("Create credit note")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/credit-notes")}
          onSubmit={submit}
        />
      </Card>
    </>
  );
}
