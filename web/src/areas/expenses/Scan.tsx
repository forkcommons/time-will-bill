import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  Button,
  Card,
  ErrorBox,
  Facts,
  Form,
  Loading,
  Money,
  PageHead,
  Stack,
  t,
  toFormData,
  today,
  useSettings,
  useToast,
  type Values,
} from "../../kit";
import { expenseFields } from "./fields.ts";
import { expensesApi, scanLanguages, useCategoryDirectory, useChoices } from "./parts.tsx";
import type { Expense, ReceiptData, Suggestions } from "./types/index.ts";

interface ScanReply {
  success: boolean;
  receipt_data: ReceiptData;
  suggestions: Suggestions;
}

interface Scanned {
  suggestions: Suggestions;
  receipt: ReceiptData;
  file: File;
}

export default function ScanReceipt() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const choices = useChoices();
  const directory = useCategoryDirectory();
  const ocr = useQuery({
    queryKey: ["expenses", "ocr"],
    queryFn: () => api.get<{ available: boolean }>(`${expensesApi}/ocr-status`),
  });
  const [scanned, setScanned] = useState<Scanned | null>(null);

  const scan = async (values: Values) => {
    const file = values.receipt_file;
    if (!(file instanceof File)) return;
    const form = new FormData();
    form.append("receipt_file", file);
    form.append("lang", String(values.lang ?? "eng"));
    const reply = await api.post<ScanReply>(`${expensesApi}/scan-receipt`, form);
    setScanned({ suggestions: reply.suggestions, receipt: reply.receipt_data, file });
    toast(t("Receipt scanned successfully. Check the fields and save the expense."));
  };

  const create = async (values: Values) => {
    if (!scanned) return;
    const chosen = values.receipt_file instanceof File ? values.receipt_file : scanned.file;
    const body = toFormData({ ...values, receipt_file: chosen });
    const reply = await api.post<{ expense: Expense }>(expensesApi, body);
    await client.invalidateQueries({ queryKey: ["expenses"] });
    toast(t("Expense created successfully from scanned receipt"));
    await navigate(`/expenses/${reply.expense.id}`);
  };

  const s = scanned?.suggestions;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Scan Receipt")}
        sub={t("Upload a receipt picture or PDF and read its details")}
        back={{ to: "/expenses", label: t("Expenses") }}
      />
      <ErrorBox error={ocr.error} retry={() => void ocr.refetch()} />
      {ocr.data && !ocr.data.available && (
        <Card title={t("Receipt reading is not available")}>
          <Stack>
            <p>{t("This computer does not have the helper that reads receipt pictures. You can still add the expense by hand.")}</p>
            <div>
              <Button onClick={() => void navigate("/expenses/new")}>{t("Create expense manually")}</Button>
            </div>
          </Stack>
        </Card>
      )}
      {ocr.data?.available && !scanned && (
        <Card title={t("Receipt File")}>
          <Form
            fields={[
              {
                name: "receipt_file",
                label: t("Upload receipt"),
                type: "file",
                required: true,
                accept: ".png,.jpg,.jpeg,.gif,.pdf",
                help: t("Allowed types: PNG, JPG, JPEG, GIF, PDF"),
              },
              {
                name: "lang",
                label: t("Language on the receipt"),
                type: "choice",
                options: scanLanguages(),
              },
            ]}
            values={{ lang: "eng" }}
            submitLabel={t("Scan Receipt")}
            onCancel={() => void navigate("/expenses")}
            onSubmit={scan}
          />
        </Card>
      )}
      {scanned && s && (
        <>
          <Card
            title={t("Scanned Receipt")}
            actions={
              <Button small onClick={() => setScanned(null)}>
                {t("Scan another receipt")}
              </Button>
            }
          >
            <Facts
              items={[
                [t("Vendor"), <span data-raw="">{s.vendor ?? "—"}</span>],
                [t("Date"), <span data-raw="">{s.expense_date ?? "—"}</span>],
                [t("Total"), <Money value={s.amount ?? null} />],
                [t("Tax"), <Money value={s.tax_amount ?? null} />],
              ]}
            />
          </Card>
          {choices.data && directory.data ? (
            <Card title={t("Create Expense from Scan")}>
              <Form
                fields={expenseFields(choices.data, undefined, directory.data.expense_categories)}
                values={{
                  title: s.title ?? "",
                  category: "",
                  amount: s.amount ?? "",
                  tax_amount: s.tax_amount ?? "",
                  expense_date: s.expense_date ?? today(settings.timezone),
                  currency_code: s.currency_code ?? settings.currency ?? "EUR",
                  vendor: s.vendor ?? "",
                  reimbursable: true,
                  billable: false,
                  tags: [],
                }}
                submitLabel={t("Create Expense")}
                onCancel={() => setScanned(null)}
                onSubmit={create}
              />
            </Card>
          ) : (
            <Loading />
          )}
        </>
      )}
    </Stack>
  );
}
