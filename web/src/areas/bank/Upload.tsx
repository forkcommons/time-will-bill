import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, ApiError, Card, Form, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { bankApi } from "./parts.tsx";
import type { ImportReply } from "./types/index.ts";

export default function BankUpload() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const submit = async (values: Values) => {
    const file = values.statement;
    if (!(file instanceof File)) {
      const message = t("Please choose a statement file");
      throw new ApiError(422, message, "", { statement: message });
    }
    const form = new FormData();
    form.append("statement", file);
    const label = String(values.account_label ?? "").trim();
    if (label) form.append("account_label", label);
    const reply = await api.post<ImportReply>(`${bankApi}/import`, form);
    await client.invalidateQueries({ predicate: (q) => typeof q.queryKey[0] === "string" && q.queryKey[0].startsWith("bank") });
    toast(reply.imported > 0 ? t("{count} transactions imported", { count: reply.imported }) : t("No transactions found in file"));
    await navigate("/payments/reconciliation");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Upload Bank Statement")}
        sub={t("Import CAMT.053 XML or CSV (date, amount, reference, counterparty)")}
        back={{ to: "/payments/reconciliation", label: t("Bank Reconciliation") }}
      />
      <Card>
        <Form
          fields={[
            {
              name: "account_label",
              label: t("Account label"),
              type: "text",
              placeholder: t("Operating account"),
              maxLength: 120,
            },
            {
              name: "statement",
              label: t("Statement file"),
              type: "file",
              accept: ".csv,.xml,text/csv,application/xml,text/xml",
              required: true,
              help: t("CSV columns: date, amount, reference, counterparty (flexible headers)."),
            },
          ]}
          submitLabel={t("Import")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/payments/reconciliation")}
          onSubmit={submit}
        />
      </Card>
    </Stack>
  );
}
