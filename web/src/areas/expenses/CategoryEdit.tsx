import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import { categoryFields, categoryValues, newCategoryValues } from "./fields.ts";
import { categoriesApi, useCategory } from "./parts.tsx";
import type { ExpenseCategory } from "./types/index.ts";

export default function ExpenseCategoryEdit() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useCategory(id);
  if (id !== undefined && !query.data) {
    return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  }
  const save = async (values: Values) => {
    if (id === undefined) {
      await api.post<{ expense_category: ExpenseCategory }>(categoriesApi, values);
      await client.invalidateQueries({ queryKey: ["expense_categories"] });
      toast(t("Expense category created successfully"));
      await navigate("/expense-categories");
    } else {
      await api.put(`${categoriesApi}/${id}`, values);
      await client.invalidateQueries({ queryKey: ["expense_categories"] });
      toast(t("Expense category updated successfully"));
      await navigate(`/expense-categories/${id}`);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={id === undefined ? t("New Expense Category") : t("Edit Expense Category")}
        sub={id === undefined ? t("Create a new expense category") : t("Update category details")}
        back={{
          to: id === undefined ? "/expense-categories" : `/expense-categories/${id}`,
          label: t("Expense Categories"),
        }}
      />
      <Card>
        <Form
          fields={categoryFields()}
          values={id !== undefined && query.data ? categoryValues(query.data) : newCategoryValues()}
          submitLabel={id === undefined ? t("Create Category") : t("Update Category")}
          onCancel={() =>
            void navigate(id === undefined ? "/expense-categories" : `/expense-categories/${id}`)
          }
          onSubmit={save}
        />
      </Card>
    </Stack>
  );
}
