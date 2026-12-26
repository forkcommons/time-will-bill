import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ApiError,
  api,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DataTable,
  DateText,
  ErrorBox,
  Form,
  PageHead,
  Stack,
  t,
  useLive,
  useMe,
  useToast,
  type Page,
} from "../../kit";
import {
  PeriodBadge,
  RejectDialog,
  lockedPeriodsCsv,
  periodStatuses,
  periodsApi,
  policyApi,
} from "./parts.tsx";
import type {
  PeriodChoices,
  TimesheetPeriod,
  TimesheetPolicy,
} from "./types/index.ts";

interface PolicyReply {
  timesheet_policy: TimesheetPolicy;
}

export default function PeriodsPage() {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const isAdmin = me.user.is_admin;
  const [formKey, setFormKey] = useState(0);
  const [rejecting, setRejecting] = useState<TimesheetPeriod | null>(null);
  const [deleting, setDeleting] = useState<TimesheetPeriod | null>(null);

  const choices = useQuery({
    queryKey: ["approvals", "period-choices"],
    queryFn: () => api.get<PeriodChoices>(`${periodsApi}/choices`),
  });
  const policy = useQuery({
    queryKey: ["approvals", "policy"],
    queryFn: () => api.get<PolicyReply>(policyApi),
  });
  const canApprove = policy.isSuccess;
  useLive("timesheet_period.", () => void client.invalidateQueries({ queryKey: ["timesheet_periods"] }));

  const users = choices.data?.users ?? [];
  const refresh = () => client.invalidateQueries({ queryKey: ["timesheet_periods"] });
  const run = async (work: () => Promise<unknown>, message: string) => {
    try {
      await work();
      await refresh();
      toast(message);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const submit = (period: TimesheetPeriod) =>
    void run(
      () => api.post(`${periodsApi}/${period.id}/submit`, {}),
      t("Timesheet period submitted"),
    );
  const approve = (period: TimesheetPeriod) =>
    void run(
      () => api.post(`${periodsApi}/${period.id}/approve`, {}),
      t("Timesheet period approved"),
    );
  const close = (period: TimesheetPeriod) =>
    void run(
      () => api.post(`${periodsApi}/${period.id}/close`, {}),
      t("Timesheet period closed"),
    );
  const reject = async (reason: string) => {
    if (!rejecting) return;
    await api.post(`${periodsApi}/${rejecting.id}/reject`, { reason });
    await refresh();
    toast(t("Timesheet period rejected"));
  };
  const remove = async () => {
    if (!deleting) return;
    await api.del(`${periodsApi}/${deleting.id}`);
    await refresh();
    toast(t("Timesheet period deleted"));
  };

  const canDelete = (period: TimesheetPeriod) =>
    (period.status === "draft" || period.status === "rejected") &&
    (period.user_id === me.user.id || isAdmin);
  const policyDenied = policy.error instanceof ApiError && policy.error.status === 403;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Timesheet Periods")}
        sub={t("Submit your week, approve it, and lock old weeks.")}
        actions={
          canApprove ? (
            <a className="btn" href={lockedPeriodsCsv} download>
              {t("Locked Periods CSV")}
            </a>
          ) : undefined
        }
      />

      <Card title={t("Create/Get Period")}>
        <Form
          key={formKey}
          fields={[
            {
              name: "reference_date",
              label: t("Reference date"),
              type: "date",
              help: t("The week that holds this day is made, or found. Leave it empty for this week."),
            },
          ]}
          values={{ reference_date: "" }}
          submitLabel={t("Create/Get Period")}
          onSubmit={async (values) => {
            await api.post(periodsApi, values);
            setFormKey((k) => k + 1);
            await refresh();
            toast(t("Timesheet period is ready."));
          }}
        />
      </Card>

      <Card title={t("Timesheet Periods")}>
        <DataTable<TimesheetPeriod>
          id="timesheet_periods"
          load={(params) => api.get<Page<TimesheetPeriod>>(periodsApi, params)}
          search={false}
          filters={[
            { name: "status", label: t("Status"), options: periodStatuses() },
            ...(isAdmin && users.length > 1
              ? [
                  {
                    name: "user_id",
                    label: t("User"),
                    options: users.map((u) => ({ value: String(u.id), label: u.username })),
                  },
                ]
              : []),
            { name: "start_date", label: t("Start date"), type: "date" as const },
            { name: "end_date", label: t("End date"), type: "date" as const },
          ]}
          columns={[
            {
              id: "period_start",
              label: t("Period"),
              sort: true,
              render: (period) => (
                <span className="num">
                  <DateText value={period.period_start} /> – <DateText value={period.period_end} />
                </span>
              ),
            },
            ...(isAdmin
              ? [
                  {
                    id: "user",
                    label: t("User"),
                    render: (period: TimesheetPeriod) => (
                      <span className="num">
                        <Data>{period.username ?? "—"}</Data>
                      </span>
                    ),
                  },
                ]
              : []),
            {
              id: "status",
              label: t("Status"),
              sort: true,
              render: (period) => <PeriodBadge status={period.status} />,
            },
            {
              id: "submitted_at",
              label: t("Submitted"),
              render: (period) => <DateText value={period.submitted_at} />,
            },
            {
              id: "approved_at",
              label: t("Approved"),
              render: (period) => <DateText value={period.approved_at} />,
            },
            {
              id: "closed_at",
              label: t("Closed"),
              render: (period) => <DateText value={period.closed_at} />,
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (period) => (
                <span className="row">
                  {period.status !== "closed" && period.user_id === me.user.id && (
                    <Button small onClick={() => submit(period)}>
                      {t("Submit")}
                    </Button>
                  )}
                  {canApprove &&
                    (period.status === "submitted" || period.status === "rejected") && (
                      <>
                        <Button small variant="primary" onClick={() => approve(period)}>
                          {t("Approve")}
                        </Button>
                        <Button small variant="danger" onClick={() => setRejecting(period)}>
                          {t("Reject")}
                        </Button>
                      </>
                    )}
                  {isAdmin && period.status !== "closed" && (
                    <Button small variant="danger" onClick={() => close(period)}>
                      {t("Close")}
                    </Button>
                  )}
                  {canDelete(period) && (
                    <Button small variant="danger" onClick={() => setDeleting(period)}>
                      {t("Delete")}
                    </Button>
                  )}
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No timesheet periods yet"),
            text: t("Create a period for this week to submit your hours."),
          }}
        />
      </Card>

      {isAdmin && policy.data && (
        <Card title={t("Timesheet Policy")}>
          <Form
            key={`${policy.data.timesheet_policy.id}-${policy.data.timesheet_policy.updated_at}`}
            fields={[
              {
                name: "auto_lock_days",
                label: t("Auto lock days"),
                type: "number",
                help: t(
                  "The daily job closes approved or submitted weeks that ended at least this many days ago. Leave it empty for no automatic lock.",
                ),
              },
              {
                name: "approver_user_ids",
                label: t("Approvers"),
                type: "multi",
                options: users.map((u) => ({ value: String(u.id), label: u.username })),
                help: t("These people may approve timesheet periods."),
              },
              {
                name: "enable_multi_level_approval",
                label: t("Enable multi-level approval"),
                type: "switch",
                help: t(
                  "Two approvers in order: the first records the primary approval, the second completes it.",
                ),
              },
              {
                name: "require_rejection_comment",
                label: t("Require rejection comment"),
                type: "switch",
              },
              { name: "enable_admin_override", label: t("Enable admin override"), type: "switch" },
            ]}
            values={{
              auto_lock_days: policy.data.timesheet_policy.auto_lock_days ?? "",
              approver_user_ids: policy.data.timesheet_policy.approver_user_ids.map(String),
              enable_multi_level_approval: policy.data.timesheet_policy.enable_multi_level_approval,
              require_rejection_comment: policy.data.timesheet_policy.require_rejection_comment,
              enable_admin_override: policy.data.timesheet_policy.enable_admin_override,
            }}
            submitLabel={t("Save policy")}
            onSubmit={async (values) => {
              await api.put(policyApi, values);
              await client.invalidateQueries({ queryKey: ["approvals", "policy"] });
              toast(t("Timesheet policy updated."));
            }}
          />
        </Card>
      )}
      {policy.error && !policyDenied && (
        <ErrorBox error={policy.error} retry={() => void policy.refetch()} />
      )}

      <RejectDialog
        open={rejecting !== null}
        title={t("Reject Timesheet Period")}
        onClose={() => setRejecting(null)}
        onReject={reject}
      />
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete timesheet period")}
        lost={t("The period is lost. The hours of its week become open to changes again.")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
