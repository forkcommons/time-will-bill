import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  Card,
  EmptyState,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import type { SavedViewChoice } from "./types/index.ts";

const SCHEDULES = "/api/reports/scheduled";

const cadences = (): Field["options"] => [
  { value: "daily", label: t("Daily") },
  { value: "weekly", label: t("Weekly") },
  { value: "monthly", label: t("Monthly") },
  { value: "custom-cron", label: t("Custom (Cron)") },
];

const modes = (): Field["options"] => [
  { value: "single", label: t("All reports to recipients below") },
  { value: "mapping", label: t("Per value: from Salesman Email Mappings") },
  { value: "template", label: t("Per value: from an email template") },
];

export default function CreateScheduledReport() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const views = useQuery({
    queryKey: ["saved-views"],
    queryFn: () => api.get<{ saved_views: SavedViewChoice[] }>("/api/reports/saved-views"),
  });
  const list = views.data?.saved_views ?? [];
  const fields: Field[] = [
    {
      name: "saved_view_id",
      label: t("Report View"),
      type: "choice",
      required: true,
      options: list.map((v) => ({ value: String(v.id), label: v.name })),
      help: t("Select a saved report view to schedule"),
    },
    {
      name: "recipients",
      label: t("Email Recipients"),
      type: "text",
      required: true,
      placeholder: t("name@example.test, other@example.test"),
      help: t("Enter one or more email addresses, separated by commas. When using Mapping or Template, these are the fallback recipients."),
    },
    { name: "cadence", label: t("Frequency"), type: "choice", required: true, options: cadences() },
    {
      name: "cron",
      label: t("Cron Expression"),
      type: "text",
      placeholder: "0 8 * * *",
      help: t("Cron format: minute hour day month weekday"),
      showIf: (v) => v.cadence === "custom-cron",
    },
    {
      name: "use_last_month_dates",
      label: t("Use the previous calendar month as the date range"),
      type: "switch",
      help: t("For monthly runs: the report uses the first and last day of the previous month."),
      showIf: (v) => v.cadence === "monthly",
    },
    {
      name: "split_by_custom_field",
      label: t("Split the report by a custom field value"),
      type: "switch",
      help: t("A separate report is made for each unique value of the field, for example for each salesman."),
    },
    {
      name: "custom_field_name",
      label: t("Custom Field Name"),
      type: "text",
      placeholder: "salesman",
      help: t("The custom field of the client to split on (for example salesman)."),
      showIf: (v) => Boolean(v.split_by_custom_field),
    },
    {
      name: "email_distribution_mode",
      label: t("Email distribution"),
      type: "choice",
      options: modes(),
      showIf: (v) => Boolean(v.split_by_custom_field),
    },
    {
      name: "recipient_email_template",
      label: t("Recipient email template"),
      type: "text",
      placeholder: "{value}@example.test",
      help: t("Use {value} for the value, or {value_lower} for it in small letters."),
      showIf: (v) => Boolean(v.split_by_custom_field) && v.email_distribution_mode === "template",
    },
  ];

  const save = async (values: Values) => {
    await api.post(SCHEDULES, {
      saved_view_id: Number(values.saved_view_id),
      recipients: values.recipients,
      cadence: values.cadence,
      cron: values.cron ?? null,
      timezone: null,
      split_by_custom_field: Boolean(values.split_by_custom_field),
      custom_field_name: values.custom_field_name ?? null,
      email_distribution_mode: values.email_distribution_mode ?? null,
      recipient_email_template: values.recipient_email_template ?? null,
      use_last_month_dates: Boolean(values.use_last_month_dates),
    });
    await client.invalidateQueries({ queryKey: ["scheduled-reports"] });
    toast(t("Scheduled report created successfully."));
    await navigate("/reports/scheduled");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Schedule Report")}
        sub={t("Set up automated email delivery for reports")}
        back={{ to: "/reports/scheduled", label: t("Scheduled Reports") }}
      />
      <ErrorBox error={views.error} retry={() => void views.refetch()} />
      {views.isPending ? (
        <Loading />
      ) : list.length === 0 ? (
        <EmptyState
          title={t("No saved report views yet")}
          text={t("Save a report as a view in Reports first, then schedule it here.")}
        >
          <LinkButton to="/reports" variant="primary">
            {t("Go to Reports")}
          </LinkButton>
        </EmptyState>
      ) : (
        <Card>
          <Form
            fields={fields}
            values={{ cadence: "daily", email_distribution_mode: "single", split_by_custom_field: false }}
            submitLabel={t("Create Schedule")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/reports/scheduled")}
            onSubmit={save}
          />
        </Card>
      )}
    </Stack>
  );
}
