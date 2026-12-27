// One saved custom report: a single report or one report per value of a custom field.
import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Button,
  Card,
  Data,
  ErrorBox,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
} from "../../kit";
import {
  asRows,
  asSummary,
  builderApi,
  ReportBody,
  ReportSummary,
  ReportTable,
  ShareDialog,
  type ReportConfig,
} from "./parts.tsx";
import type { BuilderView } from "./types/index.ts";

export default function ReportView() {
  const params = useParams();
  const id = Number(params.id);
  const query = useQuery({
    queryKey: ["ownreports", "view", id],
    queryFn: () => api.get<BuilderView>(`${builderApi}/${id}`),
    enabled: Boolean(id),
  });
  const [shareOpen, setShareOpen] = useState(false);
  if (query.isPending) return <Loading />;
  if (query.error || !query.data) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const data = query.data;
  const view = data.saved_view;
  const config = data.config as unknown as ReportConfig;
  return (
    <Stack gap="large">
      <PageHead
        title={view.name}
        raw
        sub={t("Custom Report")}
        back={{ to: "/reports/builder/saved", label: t("Saved Views") }}
        actions={
          <>
            <LinkButton to={`/reports/builder/${view.id}/edit`}>{t("Edit")}</LinkButton>
            <Button onClick={() => setShareOpen(true)}>{t("Share")}</Button>
          </>
        }
      />
      {data.iterative ? (
        <Stack gap="large">
          <p className="muted">
            {t("One report per value of")}{" "}
            <Data>{data.iterative.custom_field_name}</Data>
          </p>
          {Object.entries(data.iterative.reports).length === 0 && (
            <p className="muted">{t("No unique values found for this custom field.")}</p>
          )}
          {Object.entries(data.iterative.reports).map(([value, report]) => {
            const summary = asSummary(report);
            return (
              <Card key={value} title={t("Iterative Report")}>
                <Stack gap="small">
                  <h3>
                    <Data>{data.iterative?.custom_field_name ?? ""}</Data>: <Data>{value}</Data>
                  </h3>
                  <p className="muted">
                    {t("{count} entries", { count: Number(summary.total_entries ?? 0) })} ·{" "}
                    <Hours hours={Number(summary.total_hours ?? 0)} />
                  </p>
                  <ReportTable rows={asRows(report)} />
                  <ReportSummary summary={summary} />
                </Stack>
              </Card>
            );
          })}
        </Stack>
      ) : (
        <Card>
          <ReportBody config={config} data={data.report_data} />
        </Card>
      )}
      <ShareDialog open={shareOpen} onClose={() => setShareOpen(false)} viewId={view.id} viewName={view.name} />
    </Stack>
  );
}
