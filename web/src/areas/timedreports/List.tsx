import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import type { Schedule, TriggerOutcome } from "./types/index.ts";

const SCHEDULES = "/api/reports/scheduled";

const cadenceLabel = (cadence: string): string => {
  switch (cadence) {
    case "daily":
      return t("Daily");
    case "weekly":
      return t("Weekly");
    case "monthly":
      return t("Monthly");
    case "custom-cron":
      return t("Chosen days and time");
    default:
      return cadence;
  }
};

const DAY_NAMES = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/** A simple cron line (minute hour * * weekday) in plain words, or the saved time named. */
function cronPlain(cron: string | null): string | null {
  if (!cron || !cron.trim()) return null;
  const fields = cron.trim().split(/\s+/);
  if (fields.length !== 5 || !/^\d+$/.test(fields[0]!) || !/^\d+$/.test(fields[1]!) || fields[2] !== "*" || fields[3] !== "*") {
    return t("Saved custom time");
  }
  const minute = Number(fields[0]);
  const hour = Number(fields[1]);
  if (minute > 59 || hour > 23) return t("Saved custom time");
  const time = `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
  if (fields[4] === "*") return t("Every day at {time}", { time });
  const names: string[] = [];
  for (const part of fields[4]!.split(",")) {
    if (!/^\d+$/.test(part)) return t("Saved custom time");
    const day = Number(part) % 7;
    const name = t(DAY_NAMES[day]!);
    if (!names.includes(name)) names.push(name);
  }
  if (names.length === 0) return t("Saved custom time");
  return t("{days} at {time}", { days: names.join(", "), time });
}

const modeLabel = (mode: string | null): string => {
  switch (mode) {
    case "mapping":
      return t("from Salesman Email Mappings");
    case "template":
      return t("from an email template");
    default:
      return t("to the recipients below");
  }
};

export default function ScheduledReports() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<Schedule | null>(null);
  const query = useQuery({
    queryKey: ["scheduled-reports"],
    queryFn: () => api.get<{ schedules: Schedule[] }>(SCHEDULES),
  });
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["scheduled-reports"] });
  };
  const toggle = async (schedule: Schedule) => {
    try {
      await api.post(`${SCHEDULES}/${schedule.id}/toggle`, {});
      await refresh();
      toast(t("Schedule updated"));
    } catch (error) {
      toast(error instanceof Error ? error.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  const trigger = async (schedule: Schedule) => {
    try {
      const reply = await api.post<TriggerOutcome>(`${SCHEDULES}/${schedule.id}/trigger`, {});
      await refresh();
      toast(reply.message);
    } catch (error) {
      toast(error instanceof Error ? error.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  const fix = async (schedule: Schedule) => {
    try {
      const reply = await api.post<{ message: string }>(`/api/v1/reports/scheduled/${schedule.id}/fix`, {});
      await refresh();
      toast(reply.message);
    } catch (error) {
      toast(error instanceof Error ? error.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  const remove = async () => {
    if (!deleting) return;
    await api.post(`/api/v1/reports/scheduled/${deleting.id}/delete`, {});
    await refresh();
    toast(t("Scheduled report deleted successfully."));
  };

  const schedules = query.data?.schedules ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Scheduled Reports")}
        sub={t("Automated report delivery by email")}
        actions={
          <>
            <LinkButton to="/reports/unpaid-hours">{t("Unpaid Hours Report")}</LinkButton>
            <LinkButton to="/reports/scheduled/new" variant="primary">
              {t("Schedule Report")}
            </LinkButton>
          </>
        }
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending ? (
        <Loading />
      ) : schedules.length === 0 ? (
        <EmptyState
          title={t("No Scheduled Reports")}
          text={t("Create scheduled reports to automatically receive reports via email.")}
        >
          <LinkButton to="/reports/scheduled/new" variant="primary">
            {t("Schedule Report")}
          </LinkButton>
        </EmptyState>
      ) : (
        <Card>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Report")}</th>
                  <th scope="col">{t("Recipients")}</th>
                  <th scope="col">{t("Frequency")}</th>
                  <th scope="col">{t("Next Run")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col" className="end">
                    {t("Actions")}
                  </th>
                </tr>
              </thead>
              <tbody>
                {schedules.map((schedule) => (
                  <tr key={schedule.id}>
                    <td data-label={t("Report")}>
                      <div>
                        {schedule.saved_view_name ? <Data>{schedule.saved_view_name}</Data> : <Badge tone="bad">{t("Error")}</Badge>}
                      </div>
                      {schedule.split_by_salesman && schedule.salesman_field_name && (
                        <div className="muted">
                          {t("Split by")}: <Data>{schedule.salesman_field_name}</Data>
                        </div>
                      )}
                      {schedule.split_by_salesman && (
                        <div className="muted">
                          {t("Distribution")}: {modeLabel(schedule.email_distribution_mode)}
                        </div>
                      )}
                    </td>
                    <td data-label={t("Recipients")}>
                      <div data-raw="">{schedule.recipients}</div>
                      {schedule.recipient_email_template && (
                        <div className="muted">
                          {t("Template")}: <Data>{schedule.recipient_email_template}</Data>
                        </div>
                      )}
                    </td>
                    <td data-label={t("Frequency")}>
                      <Badge tone="info">{cadenceLabel(schedule.cadence)}</Badge>
                      {schedule.cadence === "custom-cron" && cronPlain(schedule.cron) && (
                        <div className="muted">{cronPlain(schedule.cron)}</div>
                      )}
                    </td>
                    <td data-label={t("Next Run")}>
                      {schedule.next_run_at ? <DateText value={schedule.next_run_at} /> : <span className="muted">{t("Not scheduled")}</span>}
                    </td>
                    <td data-label={t("Status")}>
                      {schedule.saved_view_name === null ? (
                        <Badge tone="bad">{t("Error")}</Badge>
                      ) : schedule.active ? (
                        <Badge tone="good">{t("Active")}</Badge>
                      ) : (
                        <Badge>{t("Inactive")}</Badge>
                      )}
                    </td>
                    <td data-label={t("Actions")} className="end">
                      <div className="row end">
                        {schedule.saved_view_name !== null && schedule.active && (
                          <Button small onClick={() => void trigger(schedule)}>
                            {t("Send Now")}
                          </Button>
                        )}
                        {schedule.saved_view_name === null && (
                          <Button small onClick={() => void fix(schedule)}>
                            {t("Fix")}
                          </Button>
                        )}
                        <Button small onClick={() => void toggle(schedule)}>
                          {schedule.active ? t("Pause") : t("Resume")}
                        </Button>
                        <Button small variant="danger" onClick={() => setDeleting(schedule)}>
                          {t("Delete")}
                        </Button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Scheduled Report")}
        lost={t("Are you sure you want to delete this scheduled report? The schedule is removed; the report itself stays.")}
        label={t("Delete")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
