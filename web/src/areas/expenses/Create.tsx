import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Loading,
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
import { expensesApi, useChoices } from "./parts.tsx";
import type { Expense } from "./types/index.ts";

export default function ExpenseCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const choices = useChoices();
  if (!choices.data) {
    return choices.error ? <ErrorBox error={choices.error} retry={() => void choices.refetch()} /> : <Loading />;
  }
  const create = async (values: Values) => {
    const body = values.receipt_file instanceof File ? toFormData(values) : values;
    const reply = await api.post<{ expense: Expense }>(expensesApi, body);
    await client.invalidateQueries({ queryKey: ["expenses"] });
    toast(t("Expense created successfully"));
    await navigate(`/expenses/${reply.expense.id}`);
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Create Expense")}
        sub={t("Create a new expense record")}
        back={{ to: "/expenses", label: t("Expenses") }}
      />
      <Card>
        <Form
          fields={expenseFields(choices.data)}
          values={{
            expense_date: today(settings.timezone),
            currency_code: settings.currency ?? "EUR",
            reimbursable: true,
            billable: false,
            tags: [],
          }}
          submitLabel={t("Create Expense")}
          onCancel={() => void navigate("/expenses")}
          onSubmit={create}
        />
      </Card>
    </Stack>
  );
}
