import type { ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api, Button, Card, Data, DateText, ErrorBox, Facts, Form, Grid, LinkButton, Loading, Money, Num, PageHead, Stack, StatTile, t, useLive, useMe, useToast, type Values } from "../../kit";
import { StatusBadge, perDiemApi, statusTone } from "./parts.tsx";
import { usePerDiem } from "./hooks.ts";
import type { PerDiem } from "./types/index.ts";

export default function PerDiemDetail() {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const query = usePerDiem();
  useLive("per_diem.", () => {
    void query.refetch();
    void client.invalidateQueries({ queryKey: ["per-diems"] });
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const claim: PerDiem = query.data.per_diem;
  const canEdit = me.user.is_admin || me.user.id === claim.user_id;

  const approve = async (values: Values) => {
    await api.post(`${perDiemApi}/${claim.id}/approve`, values);
    await client.invalidateQueries({ queryKey: ["per-diems"] });
    toast(t("Per diem claim approved successfully"));
  };
  const reject = async (values: Values) => {
    await api.post(`${perDiemApi}/${claim.id}/reject`, values);
    await client.invalidateQueries({ queryKey: ["per-diems"] });
    toast(t("Per diem claim rejected"));
  };
  const reimburse = async () => {
    await api.post(`${perDiemApi}/${claim.id}/reimburse`, {});
    await query.refetch();
    void client.invalidateQueries({ queryKey: ["per-diems"] });
    toast(t("Per diem claim marked as reimbursed"));
  };

  const location = <Data>{claim.city ? `${claim.city}, ${claim.country}` : claim.country}</Data>;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Per Diem Claim #{id}", { id: claim.id })}
        sub={<Data>{claim.trip_purpose}</Data>}
        back={{ to: "/per-diem", label: t("Per Diem") }}
        actions={canEdit ? <LinkButton to={`/per-diem/${claim.id}/edit`} variant="primary">{t("Edit")}</LinkButton> : undefined}
      />
      <Grid min={11}>
        <StatTile
          label={t("Total Amount")}
          value={<Money value={claim.calculated_amount} currency={claim.currency_code} />}
        />
        <StatTile label={t("Days")} value={<Num value={claim.total_days} />} />
        <StatTile tone={statusTone[claim.status]} label={t("Status")} value={<StatusBadge status={claim.status} />} />
      </Grid>
      <Card title={t("Claim Details")}>
        <Facts
          items={[
            [
              t("Period"),
              <span><DateText value={claim.start_date} /> – <DateText value={claim.end_date} /></span>,
            ],
            [t("Location"), location],
            [t("Trip Purpose"), <Data>{claim.trip_purpose}</Data>],
            ...(claim.description ? [[t("Description"), <Data>{claim.description}</Data>] as [string, ReactNode]] : []),
            ...(claim.departure_time ? [[t("Departure Time"), <span><Data>{claim.departure_time}</Data></span>] as [string, ReactNode]] : []),
            ...(claim.return_time ? [[t("Return Time"), <span><Data>{claim.return_time}</Data></span>] as [string, ReactNode]] : []),
            [t("Full Days"), <Num value={claim.full_days} />],
            [t("Half Days"), <Num value={claim.half_days} />],
            [t("Total Days"), <Num value={claim.total_days} />],
            [t("Trip Duration"), <Num value={claim.trip_duration} />],
            [t("Full Day Rate"), <Money value={claim.full_day_rate} currency={claim.currency_code} />],
            [t("Half Day Rate"), <Money value={claim.half_day_rate} currency={claim.currency_code} />],
            [t("Breakfasts Provided"), <Num value={claim.breakfast_provided} />],
            [t("Lunches Provided"), <Num value={claim.lunch_provided} />],
            [t("Dinners Provided"), <Num value={claim.dinner_provided} />],
            ...(claim.breakfast_deduction !== null
              ? [[t("Breakfast Deduction"), <Money value={claim.breakfast_deduction} currency={claim.currency_code} />] as [string, ReactNode]]
              : []),
            ...(claim.lunch_deduction !== null
              ? [[t("Lunch Deduction"), <Money value={claim.lunch_deduction} currency={claim.currency_code} />] as [string, ReactNode]]
              : []),
            ...(claim.dinner_deduction !== null
              ? [[t("Dinner Deduction"), <Money value={claim.dinner_deduction} currency={claim.currency_code} />] as [string, ReactNode]]
              : []),
            [t("Total Amount"), <Money value={claim.calculated_amount} currency={claim.currency_code} />],
            ...(claim.project ? [[t("Project"), <Data>{claim.project}</Data>] as [string, ReactNode]] : []),
            ...(claim.client ? [[t("Client"), <Data>{claim.client}</Data>] as [string, ReactNode]] : []),
            ...(claim.expense_title ? [[t("Expense"), <Data>{claim.expense_title}</Data>] as [string, ReactNode]] : []),
          ]}
        />
      </Card>
      {claim.notes && (
        <Card title={t("Notes")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{claim.notes}</p>
        </Card>
      )}
      <Card title={t("Status")}>
        <Stack>
          <div><StatusBadge status={claim.status} /></div>
          {claim.approved_by && (
            <Facts
              items={[
                [
                  claim.status === "approved" ? t("Approved By") : t("Reviewed By"),
                  <Data>{claim.approver ?? String(claim.approved_by)}</Data>,
                ],
                ...(claim.approved_at
                  ? [[t("Date"), <DateText value={claim.approved_at} />] as [string, ReactNode]]
                  : []),
              ]}
            />
          )}
          {claim.status === "rejected" && claim.rejection_reason && (
            <p><strong>{t("Rejection Reason")}:</strong> <Data>{claim.rejection_reason}</Data></p>
          )}
          {claim.reimbursed_at && (
            <Facts items={[[t("Reimbursed"), <DateText value={claim.reimbursed_at} />]]} />
          )}
        </Stack>
      </Card>
      {me.user.is_admin && claim.status === "pending" && (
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
      {me.user.is_admin && claim.status === "approved" && (
        <Card title={t("Reimbursement")}>
          <div>
            <Button onClick={() => void reimburse()}>{t("Mark as Reimbursed")}</Button>
          </div>
        </Card>
      )}
      <Card title={t("Metadata")}>
        <Facts
          items={[
            [t("Created"), <DateText value={claim.created_at} />],
            [t("Last Updated"), <DateText value={claim.updated_at} />],
          ]}
        />
      </Card>
    </Stack>
  );
}
