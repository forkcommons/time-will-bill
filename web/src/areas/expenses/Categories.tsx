import { useQuery } from "@tanstack/react-query";
import {
  api,
  Badge,
  Data,
  EmptyState,
  ErrorBox,
  Grid,
  LinkButton,
  Loading,
  Money,
  Num,
  PageHead,
  Progress,
  Row,
  Stack,
  StatTile,
  t,
} from "../../kit";
import { budgetPercent, categoriesApi } from "./parts.tsx";
import type { ExpenseCategory, Utilization } from "./types/index.ts";

function UtilizationCell({
  utilization,
  threshold,
}: {
  utilization: Utilization | null;
  threshold: number;
}) {
  if (!utilization) return <span className="muted">—</span>;
  const percent = Number(utilization.utilization_percent ?? 0);
  const tone = utilization.over_threshold ? "bad" : percent >= threshold * 0.8 ? "warn" : "good";
  return (
    <Row>
      <Progress value={budgetPercent(percent)} label={t("Budget use")} tone={tone} />
      <span data-fmt="">{percent}%</span>
    </Row>
  );
}

export default function ExpenseCategories() {
  const query = useQuery({
    queryKey: ["expense_categories", "list"],
    queryFn: () =>
      api.get<{ expense_categories: ExpenseCategory[]; count: number }>(categoriesApi, {
        include_inactive: "true",
      }),
  });
  const categories = query.data?.expense_categories ?? [];
  const active = categories.filter((c) => c.is_active).length;
  const withBudget = categories.filter((c) => c.monthly_budget !== null).length;
  const newCategory = (
    <LinkButton to="/expense-categories/new" variant="primary">
      {t("New Category")}
    </LinkButton>
  );
  return (
    <Stack gap="large">
      <PageHead
        title={t("Expense Categories")}
        sub={t("Manage expense categories and budgets")}
        actions={newCategory}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && (
        <>
          <Grid min={11}>
            <StatTile label={t("Total Categories")} value={<Num value={categories.length} />} />
            <StatTile label={t("Active Categories")} value={<Num value={active} />} tone="good" />
            <StatTile label={t("With Budgets")} value={<Num value={withBudget} />} tone="info" />
          </Grid>
          {categories.length === 0 ? (
            <EmptyState
              title={t("No expense categories found")}
              text={t("Create your first category to track spending and budgets.")}
            >
              {newCategory}
            </EmptyState>
          ) : (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Category")}</th>
                    <th scope="col">{t("Code")}</th>
                    <th scope="col" className="end">
                      {t("Monthly Budget")}
                    </th>
                    <th scope="col">{t("Utilization")}</th>
                    <th scope="col">{t("Status")}</th>
                    <th scope="col">{t("Actions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {categories.map((category) => (
                    <tr key={category.id}>
                      <td data-label={t("Category")}>
                        <div>
                          <Data>{category.name}</Data>
                        </div>
                        {category.description && (
                          <div className="muted">
                            <Data>{category.description}</Data>
                          </div>
                        )}
                      </td>
                      <td data-label={t("Code")}>
                        {category.code ? <Data>{category.code}</Data> : <span className="muted">—</span>}
                      </td>
                      <td data-label={t("Monthly Budget")} className="end">
                        {category.monthly_budget !== null ? (
                          <Money value={category.monthly_budget} />
                        ) : (
                          <span className="muted">{t("No budget")}</span>
                        )}
                      </td>
                      <td data-label={t("Utilization")}>
                        <UtilizationCell
                          utilization={category.monthly_utilization}
                          threshold={category.budget_threshold_percent}
                        />
                      </td>
                      <td data-label={t("Status")}>
                        <Badge tone={category.is_active ? "good" : "neutral"}>
                          {category.is_active ? t("Active") : t("Inactive")}
                        </Badge>
                      </td>
                      <td data-label={t("Actions")}>
                        <div className="row">
                          <LinkButton to={`/expense-categories/${category.id}`} small>
                            {t("View")}
                          </LinkButton>
                          <LinkButton to={`/expense-categories/${category.id}/edit`} small>
                            {t("Edit")}
                          </LinkButton>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </>
      )}
    </Stack>
  );
}
