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
  { value: "custom-cron", label: t("Chosen days and time") },
];

const modes = (): Field["options"] => [
  { value: "single", label: t("All reports to recipients below") },
  { value: "mapping", label: t("Per value: from Salesman Email Mappings") },
  { value: "template", label: t("Per value: from an email template") },
];

const days = (): Field["options"] => [
  { value: "1", label: t("Monday") },
  { value: "2", label: t("Tuesday") },
  { value: "3", label: t("Wednesday") },
  { value: "4", label: t("Thursday") },
  { value: "5", label: t("Friday") },
  { value: "6", label: t("Saturday") },
  { value: "0", label: t("Sunday") },
];

const hours = (): Field["options"] =>
  Array.from({ length: 24 }, (_, hour) => ({
    value: String(hour),
    label: `${String(hour).padStart(2, "0")}:00`,
  }));

const ALL_DAYS = ["1", "2", "3", "4", "5", "6", "0"];

/** The cron line for the chosen days and hour (the API keeps the cron form). */
export function cronOf(chosenDays: string[], hour: string): string {
  const unique = [...new Set(chosenDays.filter((day) => ALL_DAYS.includes(day)))];
  const order = ALL_DAYS.filter((day) => unique.includes(day));
  const weekday = order.length === 0 || order.length === ALL_DAYS.length ? "*" : order.join(",");
  const h = Math.max(0, Math.min(23, Number(hour) || 0));
  return `0 ${h} * * ${weekday}`;
}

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
      tip: t("Pick the report you want to send at the chosen time."),
    },
    {
      name: "recipients",
      label: t("Email Recipients"),
      type: "text",
      required: true,
      placeholder: t("name@example.test, other@example.test"),
      help: t("Enter one or more email addresses, separated by commas. When using Mapping or Template, these are the fallback recipients."),
    },
    {
      name: "cadence",
      label: t("Frequency"),
      type: "choice",
      required: true,
      options: cadences(),
      helpBox: {
        title: t("When the report is sent"),
        points: [
          t("Daily sends the report every day at 08:00."),
          t("Weekly sends it every Monday at 08:00."),
          t("Monthly sends it on the first day of each month at 08:00."),
          t("Chosen days and time sends it on the days and at the hour you pick."),
        ],
      },
    },
    {
      name: "days",
      label: t("Days"),
      type: "multi",
      required: true,
      options: days(),
      help: t("Choose the days when the report is sent."),
      showIf: (v) => v.cadence === "custom-cron",
    },
    {
      name: "hour",
      label: t("Hour"),
      type: "choice",
      required: true,
      options: hours(),
      help: t("The report is sent at this hour in the time zone of the office."),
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
      placeholder: t("For example, salesman"),
      help: t("The custom field of the client to split on."),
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
      placeholder: t("name@example.test"),
      help: t("Use {value} for the value, or {value_lower} for it in small letters."),
      showIf: (v) => Boolean(v.split_by_custom_field) && v.email_distribution_mode === "template",
    },
  ];

  const save = async (values: Values) => {
    const cadence = String(values.cadence);
    const chosenDays = Array.isArray(values.days) ? values.days.map(String) : [];
    const cron = cadence === "custom-cron" ? cronOf(chosenDays, String(values.hour ?? "8")) : null;
    await api.post(SCHEDULES, {
      saved_view_id: Number(values.saved_view_id),
      recipients: values.recipients,
      cadence,
      cron,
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
            values={{ cadence: "daily", email_distribution_mode: "single", split_by_custom_field: false, days: ALL_DAYS, hour: "8" }}
            submitLabel={t("Create Schedule")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/reports/scheduled")}
            onSubmit={save}
          >
            <p className="help">
              {t("An emailed report shows amounts and costs only when the person who made this schedule may see prices at the moment it is sent.")}
            </p>
          </Form>
        </Card>
      )}
    </Stack>
  );
}
