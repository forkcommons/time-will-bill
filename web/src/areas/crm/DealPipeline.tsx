import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Board, DateText, EmptyState, ErrorBox, LinkButton, Loading, Money, PageHead, Stack, t, useToast } from "../../kit";
import { dealsApi, PIPELINE_STAGES, stageLabel } from "./parts.tsx";
import type { Deal } from "./types/index.ts";

export default function DealPipeline() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["deals", "pipeline"],
    queryFn: () => api.get<{ deals: Deal[] }>(`${dealsApi}/pipeline`),
  });
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return <Loading />;
  const deals = query.data.deals;
  const columns = PIPELINE_STAGES.map((stage) => ({
    id: stage,
    title: stageLabel(stage),
    items: deals.filter((deal) => deal.stage === stage),
  }));
  const move = async (id: string, column: string, _index: number) => {
    try {
      await api.put(`${dealsApi}/${id}/stage`, { stage: column });
      await client.invalidateQueries({ queryKey: ["deals"] });
      toast(t("Deal stage updated"));
    } catch (error) {
      toast(error instanceof Error ? error.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Sales Pipeline")}
        sub={t("Drag deals between stages to update the pipeline")}
        back={{ to: "/deals", label: t("Deals") }}
        actions={
          <>
            <LinkButton to="/deals/forecast">{t("Forecast")}</LinkButton>
            <LinkButton to="/deals/new" variant="primary">{t("New Deal")}</LinkButton>
          </>
        }
      />
      {deals.length === 0 ? (
        <EmptyState
          title={t("No Deals Yet")}
          text={t("Deals help you manage your sales pipeline from first contact to close. Create your first deal to get started!")}
          page
        >
          <LinkButton to="/deals/new" variant="primary">{t("Create First Deal")}</LinkButton>
        </EmptyState>
      ) : (
        <Board<Deal>
          columns={columns}
          id={(deal) => String(deal.id)}
          name={(deal) => deal.name}
          onMove={(id, column, index) => void move(id, column, index)}
          render={(deal) => (
            <div className="stack small">
              <Link to={`/deals/${deal.id}`}><strong data-raw="">{deal.name}</strong></Link>
              {deal.client_name && <span className="muted" data-raw="">{deal.client_name}</span>}
              {deal.value !== null && <Money value={deal.value} currency={deal.currency_code} />}
              <div className="row between">
                {deal.probability === null ? <span /> : <span data-fmt="">{deal.probability}%</span>}
                <DateText value={deal.expected_close_date} />
              </div>
            </div>
          )}
        />
      )}
    </Stack>
  );
}
