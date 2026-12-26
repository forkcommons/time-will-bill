import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, ConfirmDelete, DataTable, DateText, LinkButton, Money, PageHead, Stack, t, useLive, useToast, type Page } from "../../kit";
import { ratesApi } from "./parts.tsx";
import type { PerDiemRate } from "./types/index.ts";

export default function RatesList() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<PerDiemRate | null>(null);
  useLive("per_diem_rate.", () => void client.invalidateQueries({ queryKey: ["rates"] }));

  const remove = async () => {
    if (!deleting) return;
    await api.del(`${ratesApi}/${deleting.id}`);
    await client.invalidateQueries({ queryKey: ["rates"] });
    toast(t("Per diem rate deleted successfully"));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Per Diem Rates")}
        sub={t("Manage per diem rates by location")}
        back={{ to: "/per-diem", label: t("Per Diem") }}
        actions={<LinkButton to="/per-diem/rates/new" variant="primary">{t("New Rate")}</LinkButton>}
      />
      <Card>
        <DataTable<PerDiemRate>
          id="rates"
          load={(params) => api.get<Page<PerDiemRate>>(ratesApi, params)}
          search={false}
          columns={[
            {
              id: "country",
              label: t("Location"),
              sort: true,
              render: (rate) => (
                <span data-raw="">{rate.city ? `${rate.city}, ` : ""}{rate.country}</span>
              ),
            },
            {
              id: "full_day_rate",
              label: t("Full Day Rate"),
              sort: true,
              end: true,
              render: (rate) => <Money value={rate.full_day_rate} currency={rate.currency_code} />,
            },
            {
              id: "half_day_rate",
              label: t("Half Day Rate"),
              sort: true,
              end: true,
              render: (rate) => <Money value={rate.half_day_rate} currency={rate.currency_code} />,
            },
            {
              id: "currency_code",
              label: t("Currency"),
              render: (rate) => <span data-raw="">{rate.currency_code}</span>,
            },
            {
              id: "effective_from",
              label: t("Effective From"),
              sort: true,
              render: (rate) => (
                <span>
                  <DateText value={rate.effective_from} />
                  {rate.effective_to && (
                    <span className="muted"> – <DateText value={rate.effective_to} /></span>
                  )}
                </span>
              ),
            },
            {
              id: "is_active",
              label: t("Status"),
              render: (rate) => (
                <Badge tone={rate.is_active ? "good" : "neutral"}>
                  {rate.is_active ? t("Active") : t("Inactive")}
                </Badge>
              ),
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (rate) => (
                <span className="row">
                  <LinkButton to={`/per-diem/rates/${rate.id}/edit`} small>{t("Edit")}</LinkButton>
                  <Button small variant="danger" onClick={() => setDeleting(rate)}>{t("Delete")}</Button>
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No per diem rates found"),
            text: t("Create your first rate so per diem claims can be calculated."),
            action: <LinkButton to="/per-diem/rates/new" variant="primary">{t("New Rate")}</LinkButton>,
          }}
        />
      </Card>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Per Diem Rate")}
        lost={t("The rate is lost. Claims that used it keep their stored rates.")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
