import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  toFormData,
  useMe,
  useToast,
  type Values,
} from "../../kit";
import { expenseFields } from "./fields.ts";
import { expensesApi, useCategoryDirectory, useChoices, useExpense } from "./parts.tsx";

export default function ExpenseEdit() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const choices = useChoices();
  const directory = useCategoryDirectory();
  const expense = useExpense(id);
  if (!choices.data || !expense.data || !directory.data) {
    const error = choices.error ?? expense.error ?? directory.error;
    return error ? <ErrorBox error={error} retry={() => void expense.refetch()} /> : <Loading />;
  }
  const e = expense.data.expense;
  const owner = e.user_id === me.user.id;
  const editable = me.user.is_admin || (owner && e.status !== "approved" && e.status !== "reimbursed");
  const save = async (values: Values) => {
    const body = values.receipt_file instanceof File ? toFormData(values) : values;
    await api.patch(`${expensesApi}/${e.id}`, body);
    await client.invalidateQueries({ queryKey: ["expenses"] });
    toast(t("Expense updated successfully"));
    await navigate(`/expenses/${e.id}`);
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Expense")}
        sub={t("Update expense details")}
        back={{ to: `/expenses/${e.id}`, label: t("Expense Details") }}
      />
      {!editable && (
        <Card>
          <Stack>
            <p>{t("Cannot edit approved or reimbursed expenses")}</p>
            <div>
              <LinkButton to={`/expenses/${e.id}`}>{t("Back to the expense")}</LinkButton>
            </div>
          </Stack>
        </Card>
      )}
      {editable && (
        <Card>
          <Form
            fields={expenseFields(choices.data, e, directory.data.expense_categories)}
            values={{ ...e }}
            submitLabel={t("Update Expense")}
            onCancel={() => void navigate(`/expenses/${e.id}`)}
            onSubmit={save}
          />
        </Card>
      )}
    </Stack>
  );
}
