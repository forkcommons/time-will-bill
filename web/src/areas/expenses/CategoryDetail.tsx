import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Grid,
  LinkButton,
  Loading,
  Money,
  PageHead,
  Progress,
  Row,
  Stack,
  t,
  useToast,
} from "../../kit";
import { budgetPercent, categoriesApi, useCategory } from "./parts.tsx";
import type { Utilization } from "./types/index.ts";

function BudgetRow({
  label,
  budget,
  utilization,
  threshold,
}: {
  label: string;
  budget: number | null;
  utilization: Utilization | null;
  threshold: number;
}) {
  if (budget === null) return null;
  const percent = Number(utilization?.utilization_percent ?? 0);
  const tone = utilization?.over_threshold ? "bad" : percent >= threshold * 0.8 ? "warn" : "good";
  return (
    <Stack>
      <Row between>
        <span>{label}</span>
        <Money value={budget} />
      </Row>
      {utilization && (
        <>
          <Row>
            <Progress value={budgetPercent(percent)} label={t("Budget use")} tone={tone} />
            <span data-fmt="">{percent}%</span>
          </Row>
          <Facts
            items={[
              [t("Spent"), <Money value={utilization.spent} />],
              [t("Remaining"), <Money value={utilization.remaining_amount} />],
            ]}
          />
        </>
      )}
    </Stack>
  );
}

export default function ExpenseCategoryDetail() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useCategory(id);
  const [asking, setAsking] = useState(false);
  if (!query.data) {
    return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  }
  const c = query.data;
  const hasBudget = c.monthly_budget !== null || c.quarterly_budget !== null || c.yearly_budget !== null;
  const deactivate = async () => {
    await api.post(`${categoriesApi}/${c.id}/delete`, {});
    toast(t("Expense category deactivated"));
    await navigate("/expense-categories");
    await client.invalidateQueries({ queryKey: ["expense_categories"] });
  };
  return (
    <Stack gap="large">
      <PageHead
        title={c.name}
        raw
        sub={c.description ?? t("Expense Category Details")}
        back={{ to: "/expense-categories", label: t("Expense Categories") }}
        actions={
          <LinkButton to={`/expense-categories/${c.id}/edit`} variant="primary">
            {t("Edit Category")}
          </LinkButton>
        }
      />
      <Grid min={20}>
        <Stack gap="large">
          <Card title={t("Basic Information")}>
            <Facts
              items={[
                [t("Name"), <Data>{c.name}</Data>],
                [t("Code"), c.code ? <Data>{c.code}</Data> : <span className="muted">—</span>],
                [
                  t("Description"),
                  c.description ? <Data>{c.description}</Data> : <span className="muted">—</span>,
                ],
                [
                  t("Status"),
                  <Badge tone={c.is_active ? "good" : "neutral"}>
                    {c.is_active ? t("Active") : t("Inactive")}
                  </Badge>,
                ],
                [
                  t("Default Tax Rate"),
                  c.default_tax_rate !== null ? (
                    <span data-fmt="">{c.default_tax_rate}%</span>
                  ) : (
                    <span className="muted">—</span>
                  ),
                ],
              ]}
            />
          </Card>
          {hasBudget && (
            <Card title={t("Budget & Utilization")}>
              <Stack>
                <BudgetRow
                  label={t("Monthly Budget")}
                  budget={c.monthly_budget}
                  utilization={c.monthly_utilization}
                  threshold={c.budget_threshold_percent}
                />
                <BudgetRow
                  label={t("Quarterly Budget")}
                  budget={c.quarterly_budget}
                  utilization={c.quarterly_utilization}
                  threshold={c.budget_threshold_percent}
                />
                <BudgetRow
                  label={t("Yearly Budget")}
                  budget={c.yearly_budget}
                  utilization={c.yearly_utilization}
                  threshold={c.budget_threshold_percent}
                />
                <Facts
                  items={[
                    [
                      t("Alert Threshold"),
                      <span data-fmt="">{c.budget_threshold_percent}%</span>,
                    ],
                  ]}
                />
              </Stack>
            </Card>
          )}
        </Stack>
        <Stack gap="large">
          <Card title={t("Settings")}>
            <Facts
              items={[
                [t("Requires Receipt"), c.requires_receipt ? t("Yes") : t("No")],
                [t("Requires Approval"), c.requires_approval ? t("Yes") : t("No")],
              ]}
            />
          </Card>
          <Card title={t("Metadata")}>
            <Facts
              items={[
                [t("Created"), <DateText value={c.created_at} />],
                [t("Last Updated"), <DateText value={c.updated_at} />],
              ]}
            />
          </Card>
          <Card title={t("Actions")}>
            <Stack>
              <LinkButton to={`/expense-categories/${c.id}/edit`}>{t("Edit Category")}</LinkButton>
              {c.is_active && (
                <Button variant="danger" onClick={() => setAsking(true)}>
                  {t("Deactivate")}
                </Button>
              )}
            </Stack>
          </Card>
        </Stack>
      </Grid>
      <ConfirmDelete
        open={asking}
        title={t("Deactivate category")}
        lost={t("The category is switched off and no longer offered for new expenses. Old expenses stay.")}
        label={t("Deactivate")}
        onClose={() => setAsking(false)}
        onDelete={deactivate}
      />
    </Stack>
  );
}
