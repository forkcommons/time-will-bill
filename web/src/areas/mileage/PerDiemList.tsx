import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import { api, Card, DataTable, DateText, Grid, LinkButton, Money, Num, PageHead, StatTile, t, useLive, useMe, useToast, type BulkAction, type Page, type Params } from "../../kit";
import { ChangeStatusDialog, StatusBadge, isAdmin, perDiemApi, statuses } from "./parts.tsx";
import type { Choices, PerDiem, PerDiemSummary } from "./types/index.ts";

export default function PerDiemList() {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const [address] = useSearchParams();
  const summaryParams: Params = {
    status: address.get("status") ?? "",
    project_id: address.get("project_id") ?? "",
    client_id: address.get("client_id") ?? "",
    start_date: address.get("start_date") ?? "",
    end_date: address.get("end_date") ?? "",
  };
  const summary = useQuery({
    queryKey: ["per-diems", "summary", summaryParams],
    queryFn: () => api.get<PerDiemSummary>(`${perDiemApi}/summary`, summaryParams),
  });
  const choices = useQuery({
    queryKey: ["per-diems", "choices"],
    queryFn: () => api.get<Choices>(`${perDiemApi}/choices`),
  });
  useLive("per_diem.", () => {
    void summary.refetch();
    void client.invalidateQueries({ queryKey: ["per-diems"] });
  });

  const [bulk, setBulk] = useState<{ ids: (string | number)[]; resolve: () => void } | null>(null);
  const askStatus = (ids: (string | number)[]) =>
    new Promise<void>((resolve) => {
      setBulk({ ids, resolve });
    });
  const actions: BulkAction[] | undefined = isAdmin(me)
    ? [
        { label: t("Change Status"), run: askStatus },
        {
          label: t("Delete"),
          confirm: t("Delete the chosen per diem claims? Their days, rates and notes are lost."),
          run: async (ids) => {
            await api.post(`${perDiemApi}/bulk-delete`, { per_diem_ids: ids });
            await client.invalidateQueries({ queryKey: ["per-diems"] });
          },
        },
      ]
    : undefined;

  return (
    <>
      <PageHead
        title={t("Per Diem Claims")}
        sub={t("Manage daily allowance claims")}
        actions={
          <>
            <LinkButton to="/per-diem/rates">{t("Manage Rates")}</LinkButton>
            <LinkButton to="/per-diem/new" variant="primary">{t("New Claim")}</LinkButton>
          </>
        }
      />
      {summary.data && (
        <Grid min={12}>
          <StatTile label={t("Total Claims")} value={<Num value={summary.data.total_claims} />} />
          <StatTile label={t("Total Amount")} value={<Money value={summary.data.total_amount} />} />
        </Grid>
      )}
      <Card>
        <DataTable<PerDiem>
          id="per-diems"
          load={(params) => api.get<Page<PerDiem>>(perDiemApi, params)}
          search={false}
          filters={[
            { name: "status", label: t("Status"), options: statuses() },
            {
              name: "project_id",
              label: t("Project"),
              options: (choices.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name })),
            },
            {
              name: "client_id",
              label: t("Client"),
              options: (choices.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })),
            },
            { name: "start_date", label: t("Start Date"), type: "date" },
            { name: "end_date", label: t("End Date"), type: "date" },
          ]}
          exports={[
            { label: t("Export CSV"), path: `${perDiemApi}/export/csv` },
            { label: t("Export PDF"), path: `${perDiemApi}/export/pdf` },
          ]}
          actions={actions}
          rowLink={(claim) => `/per-diem/${claim.id}`}
          columns={[
            {
              id: "start_date",
              label: t("Period"),
              sort: true,
              render: (c) => (
                <span>
                  <DateText value={c.start_date} /> – <DateText value={c.end_date} />
                </span>
              ),
            },
            {
              id: "trip_purpose",
              label: t("Purpose"),
              sort: true,
              render: (c) => (
                <>
                  <span data-raw="">{c.trip_purpose}</span>
                  {c.project && <div className="muted" data-raw="">{c.project}</div>}
                </>
              ),
            },
            {
              id: "location",
              label: t("Location"),
              render: (c) => (
                <span>
                  <span data-raw="">{c.city ? `${c.city}, ` : ""}{c.country}</span>
                </span>
              ),
            },
            { id: "total_days", label: t("Days"), end: true, render: (c) => <Num value={c.total_days} /> },
            {
              id: "calculated_amount",
              label: t("Amount"),
              sort: true,
              end: true,
              render: (c) => <Money value={c.calculated_amount} currency={c.currency_code} />,
            },
            { id: "status", label: t("Status"), sort: true, render: (c) => <StatusBadge status={c.status} /> },
          ]}
          empty={{
            title: t("No per diem claims yet"),
            text: t("Track daily allowances and expenses for travel. Create your first per diem claim to get started!"),
            action: <LinkButton to="/per-diem/new" variant="primary">{t("New Claim")}</LinkButton>,
          }}
        />
      </Card>
      <ChangeStatusDialog
        open={bulk !== null}
        ids={bulk?.ids ?? []}
        path={`${perDiemApi}/bulk-status`}
        onClose={() => setBulk(null)}
        onSubmitted={async () => {
          const done = bulk;
          setBulk(null);
          await client.invalidateQueries({ queryKey: ["per-diems"] });
          toast(t("Done"));
          done?.resolve();
        }}
      />
    </>
  );
}
