import type { ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, Data, DateText, ErrorBox, Facts, Form, Grid, LinkButton, Loading, Money, Num, PageHead, Stack, StatTile, t, useLive, useMe, useToast, type Values } from "../../kit";
import { StatusBadge, mileageApi, statusTone } from "./parts.tsx";
import { useMileage } from "./hooks.ts";
import type { MileageEntry } from "./types/index.ts";

export default function MileageDetail() {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const query = useMileage();
  const refresh = () => void client.invalidateQueries({ queryKey: ["mileage"] });
  useLive("mileage.", () => {
    void query.refetch();
    refresh();
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const entry: MileageEntry = query.data.mileage;
  const canEdit = me.user.is_admin || me.user.id === entry.user_id;

  const approve = async (values: Values) => {
    await api.post(`${mileageApi}/${entry.id}/approve`, values);
    await client.invalidateQueries({ queryKey: ["mileage"] });
    toast(t("Mileage entry approved successfully"));
  };
  const reject = async (values: Values) => {
    await api.post(`${mileageApi}/${entry.id}/reject`, values);
    await client.invalidateQueries({ queryKey: ["mileage"] });
    toast(t("Mileage entry rejected"));
  };
  const reimburse = async () => {
    await api.post(`${mileageApi}/${entry.id}/reimburse`, {});
    await client.invalidateQueries({ queryKey: ["mileage"] });
    toast(t("Mileage entry marked as reimbursed"));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Mileage Entry #{id}", { id: entry.id })}
        sub={<Data>{entry.purpose}</Data>}
        back={{ to: "/mileage", label: t("Mileage") }}
        actions={canEdit ? <LinkButton to={`/mileage/${entry.id}/edit`} variant="primary">{t("Edit")}</LinkButton> : undefined}
      />
      <Grid min={11}>
        <StatTile
          label={t("Total Amount")}
          value={<Money value={entry.total_amount} currency={entry.currency_code} />}
        />
        <StatTile
          label={t("Distance")}
          value={<span><Num value={entry.distance_km} /> {t("km")}</span>}
        />
        <StatTile tone={statusTone[entry.status]} label={t("Status")} value={<StatusBadge status={entry.status} />} />
      </Grid>
      <Card title={t("Trip Details")}>
        <Facts
          items={[
            [t("Trip Date"), <DateText value={entry.trip_date} />],
            [t("User"), <Data>{entry.user_name ?? entry.user ?? ""}</Data>],
            [t("Purpose"), <Data>{entry.purpose}</Data>],
            ...(entry.description ? [[t("Description"), <Data>{entry.description}</Data>] as [string, ReactNode]] : []),
            [
              t("Route"),
              <span>
                <Data>{entry.start_location}</Data> → <Data>{entry.end_location}</Data>
                {entry.is_round_trip && <> <Badge tone="info">{t("Round Trip")}</Badge></>}
              </span>,
            ],
            [
              t("Distance"),
              <span>
                <Num value={entry.distance_km} /> {t("km")}
                {entry.is_round_trip && (
                  <> ({t("Total")}: <Num value={entry.total_distance_km} /> {t("km")})</>
                )}
              </span>,
            ],
            [t("Distance (miles)"), entry.distance_miles === null ? <span className="muted">—</span> : <Num value={entry.distance_miles} decimals={2} />],
            [t("Rate per km"), <Money value={entry.rate_per_km} currency={entry.currency_code} />],
            [t("Total Amount"), <Money value={entry.total_amount} currency={entry.currency_code} />],
            ...(entry.project ? [[t("Project"), <Data>{entry.project}</Data>] as [string, ReactNode]] : []),
            ...(entry.client ? [[t("Client"), <Data>{entry.client}</Data>] as [string, ReactNode]] : []),
            ...(entry.expense_title
              ? [[t("Expense"), <Data>{entry.expense_title}</Data>] as [string, ReactNode]]
              : []),
          ]}
        />
      </Card>
      {(entry.vehicle_type || entry.vehicle_description || entry.license_plate || entry.start_odometer !== null || entry.end_odometer !== null) && (
        <Card title={t("Vehicle Information")}>
          <Facts
            items={[
              ...(entry.vehicle_type ? [[t("Type"), <Data>{entry.vehicle_type}</Data>] as [string, ReactNode]] : []),
              ...(entry.vehicle_description
                ? [[t("Make/Model"), <Data>{entry.vehicle_description}</Data>] as [string, ReactNode]]
                : []),
              ...(entry.license_plate ? [[t("License Plate"), <Data>{entry.license_plate}</Data>] as [string, ReactNode]] : []),
              ...(entry.start_odometer !== null
                ? [[t("Start Odometer"), <Num value={entry.start_odometer} />] as [string, ReactNode]]
                : []),
              ...(entry.end_odometer !== null
                ? [[t("End Odometer"), <Num value={entry.end_odometer} />] as [string, ReactNode]]
                : []),
            ]}
          />
        </Card>
      )}
      {entry.notes && (
        <Card title={t("Notes")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{entry.notes}</p>
        </Card>
      )}
      <Card title={t("Status")}>
        <Stack>
          <div><StatusBadge status={entry.status} /></div>
          {entry.approved_by && (
            <Facts
              items={[
                [
                  entry.status === "approved" ? t("Approved By") : t("Reviewed By"),
                  <Data>{entry.approver ?? String(entry.approved_by)}</Data>,
                ],
                ...(entry.approved_at
                  ? [[t("Date"), <DateText value={entry.approved_at} />] as [string, ReactNode]]
                  : []),
              ]}
            />
          )}
          {entry.status === "rejected" && entry.rejection_reason && (
            <p><strong>{t("Rejection Reason")}:</strong> <Data>{entry.rejection_reason}</Data></p>
          )}
          {entry.reimbursed_at && (
            <Facts items={[[t("Reimbursed"), <DateText value={entry.reimbursed_at} />]]} />
          )}
        </Stack>
      </Card>
      {me.user.is_admin && entry.status === "pending" && (
        <Card title={t("Admin Actions")}>
          <Stack>
            <Form
              fields={[
                {
                  name: "approval_notes",
                  label: t("Approval notes"),
                  type: "textarea",
                  placeholder: t("Optional approval notes..."),
                },
              ]}
              submitLabel={t("Approve")}
              onSubmit={approve}
            />
            <Form
              fields={[
                {
                  name: "rejection_reason",
                  label: t("Rejection reason (required)"),
                  type: "textarea",
                  required: true,
                  placeholder: t("Rejection reason (required)"),
                },
              ]}
              submitLabel={t("Reject")}
              onSubmit={reject}
            />
          </Stack>
        </Card>
      )}
      {me.user.is_admin && entry.status === "approved" && (
        <Card title={t("Reimbursement")}>
          <div>
            <Button onClick={() => void reimburse()}>{t("Mark as Reimbursed")}</Button>
          </div>
        </Card>
      )}
      <Card title={t("Metadata")}>
        <Facts
          items={[
            [t("Created"), <DateText value={entry.created_at} />],
            [t("Last Updated"), <DateText value={entry.updated_at} />],
          ]}
        />
      </Card>
    </Stack>
  );
}
