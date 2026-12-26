import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import { api, Card, DataTable, DateText, Grid, LinkButton, Money, Num, PageHead, StatTile, t, useLive, useMe, useToast, type BulkAction, type Page, type Params } from "../../kit";
import { ChangeStatusDialog, StatusBadge, isAdmin, mileageApi, statuses } from "./parts.tsx";
import type { Choices, MileageEntry, MileageSummary } from "./types/index.ts";

export default function MileageList() {
  const me = useMe();
  const client = useQueryClient();
  const [address] = useSearchParams();
  const summaryParams: Params = {
    q: address.get("q") ?? "",
    status: address.get("status") ?? "",
    project_id: address.get("project_id") ?? "",
    client_id: address.get("client_id") ?? "",
    start_date: address.get("start_date") ?? "",
    end_date: address.get("end_date") ?? "",
  };
  const summary = useQuery({
    queryKey: ["mileage", "summary", summaryParams],
    queryFn: () => api.get<MileageSummary>(`${mileageApi}/summary`, summaryParams),
  });
  const choices = useQuery({
    queryKey: ["mileage", "choices"],
    queryFn: () => api.get<Choices>(`${mileageApi}/choices`),
  });
  const refresh = () => {
    void summary.refetch();
    void client.invalidateQueries({ queryKey: ["mileage"] });
  };
  useLive("mileage.", refresh);

  // Bulk status: keep the promise of DataTable open until the dialog is used or closed.
  const toast = useToast();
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
          confirm: t("Delete the chosen mileage entries? Their distance, rate and notes are lost."),
          run: async (ids) => {
            await api.post(`${mileageApi}/bulk-delete`, { mileage_ids: ids });
            await client.invalidateQueries({ queryKey: ["mileage"] });
          },
        },
      ]
    : undefined;

  return (
    <>
      <PageHead
        title={t("Mileage Tracking")}
        sub={t("Track and manage vehicle mileage expenses")}
        actions={
          <>
            <LinkButton to="/mileage/gps">{t("GPS Tracking")}</LinkButton>
            <LinkButton to="/mileage/new" variant="primary">{t("New Mileage Entry")}</LinkButton>
          </>
        }
      />
      {summary.data && (
        <Grid min={12}>
          <StatTile
            label={t("Total Distance")}
            value={<span><Num value={summary.data.total_distance} /> {t("km")}</span>}
          />
          <StatTile label={t("Total Amount")} value={<Money value={summary.data.total_amount} />} />
          <StatTile label={t("Total Entries")} value={<Num value={summary.data.total_entries} />} />
        </Grid>
      )}
      <Card>
        <DataTable<MileageEntry>
          id="mileage"
          load={(params) => api.get<Page<MileageEntry>>(mileageApi, params)}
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
            { label: t("Export CSV"), path: `${mileageApi}/export/csv` },
            { label: t("Export PDF"), path: `${mileageApi}/export/pdf` },
          ]}
          actions={actions}
          rowLink={(entry) => `/mileage/${entry.id}`}
          columns={[
            { id: "trip_date", label: t("Date"), sort: true, render: (e) => <DateText value={e.trip_date} /> },
            {
              id: "purpose",
              label: t("Purpose"),
              sort: true,
              render: (e) => (
                <>
                  <span data-raw="">{e.purpose}</span>
                  {e.project && <div className="muted" data-raw="">{e.project}</div>}
                </>
              ),
            },
            {
              id: "route",
              label: t("Route"),
              render: (e) => (
                <span>
                  <span data-raw="">{e.start_location}</span> → <span data-raw="">{e.end_location}</span>
                </span>
              ),
            },
            {
              id: "distance_km",
              label: t("Distance"),
              sort: true,
              end: true,
              render: (e) => <span><Num value={e.distance_km} /> {t("km")}</span>,
            },
            {
              id: "calculated_amount",
              label: t("Amount"),
              sort: true,
              end: true,
              render: (e) => <Money value={e.total_amount} currency={e.currency_code} />,
            },
            { id: "status", label: t("Status"), sort: true, render: (e) => <StatusBadge status={e.status} /> },
          ]}
          empty={{
            title: t("No mileage entries yet"),
            text: t("Track your business travel mileage for reimbursement. Create your first mileage entry to get started!"),
            action: <LinkButton to="/mileage/new" variant="primary">{t("New Mileage Entry")}</LinkButton>,
          }}
        />
      </Card>
      <ChangeStatusDialog
        open={bulk !== null}
        ids={bulk?.ids ?? []}
        path={`${mileageApi}/bulk-status`}
        onClose={() => setBulk(null)}
        onSubmitted={async () => {
          const done = bulk;
          setBulk(null);
          await client.invalidateQueries({ queryKey: ["mileage"] });
          toast(t("Done"));
          done?.resolve();
        }}
      />
    </>
  );
}
