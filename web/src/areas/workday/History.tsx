import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useMe,
  useSettings,
  useToast,
  type Values,
} from "../../kit";
import {
  correctionTypeLabel,
  day,
  splitLocal,
  toLocalInput,
  useClockActions,
  workdayApi,
} from "./parts.tsx";
import type { CorrectionView, HistoryDay, HistoryPage, WorkPeriod, Widget } from "./types/index.ts";

function statusLabel(status: string): string {
  switch (status) {
    case "present":
      return t("Present");
    case "absent":
      return t("Absent");
    case "partial":
      return t("Partial");
    case "holiday":
      return t("Holiday");
    default:
      return status;
  }
}

function correctionTone(status: string) {
  if (status === "applied") return "good" as const;
  if (status === "rejected") return "bad" as const;
  return "warn" as const;
}

function correctionStatusLabel(status: string): string {
  switch (status) {
    case "pending":
      return t("Pending");
    case "approved":
      return t("Approved");
    case "applied":
      return t("Applied");
    case "rejected":
      return t("Rejected");
    default:
      return status;
  }
}

function ChangeCell({ correction }: { correction: CorrectionView }) {
  const change = correction.change_summary;
  const hasAny = change.start_time || change.end_time || change.notes;
  if (!hasAny) return <span className="muted">—</span>;
  return (
    <div>
      {change.start_time && (
        <div>
          {t("Start")}: <DateText value={change.start_time} />
        </div>
      )}
      {change.end_time && (
        <div>
          {t("End")}: <DateText value={change.end_time} />
        </div>
      )}
      {change.notes && (
        <div>
          {t("Notes")}: <Data>{change.notes}</Data>
        </div>
      )}
    </div>
  );
}

function PeriodDialog({ record, period, timeZone, onClose }: { record: HistoryDay; period: WorkPeriod; timeZone: string; onClose: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  const start = splitLocal(toLocalInput(period.start_time, timeZone));
  const end = splitLocal(toLocalInput(period.end_time, timeZone));
  const submit = async (values: Values) => {
    const startTime = `${String(values.start_date)}T${String(values.start_time_time)}`;
    const endTime = values.end_date && values.end_time_time ? `${String(values.end_date)}T${String(values.end_time_time)}` : null;
    await api.post(`${workdayApi}/corrections/request`, {
      entity_type: "AttendanceWorkPeriod",
      attendance_day_id: record.id,
      entity_id: period.id,
      start_time: startTime,
      end_time: endTime,
      reason: String(values.reason ?? ""),
    });
    toast(t("Correction request submitted for review"));
    await client.invalidateQueries({ queryKey: ["workday"] });
    onClose();
  };
  return (
    <Dialog open title={t("Request change")} onClose={onClose}>
      <Form
        fields={[
          { name: "start_date", label: t("Start date"), type: "date", required: true },
          { name: "start_time_time", label: t("Start time"), type: "time", required: true },
          { name: "end_date", label: t("End date"), type: "date" },
          { name: "end_time_time", label: t("End time"), type: "time" },
          { name: "reason", label: t("Reason"), type: "text", required: true },
        ]}
        values={{
          start_date: start.date,
          start_time_time: start.time,
          end_date: end.date,
          end_time_time: end.time,
          reason: "",
        }}
        submitLabel={t("Request change")}
        onCancel={onClose}
        onSubmit={submit}
      />
    </Dialog>
  );
}

export default function WorkdayHistory() {
  const me = useMe();
  const settings = useSettings();
  const timeZone = String(settings.timezone ?? "UTC");
  const client = useQueryClient();
  const toast = useToast();
  const actions = useClockActions();
  const [page, setPage] = useState(1);
  const [formKey, setFormKey] = useState(0);
  const [editing, setEditing] = useState<{ record: HistoryDay; period: WorkPeriod } | null>(null);

  const history = useQuery({
    queryKey: ["workday", "history", page],
    queryFn: () => api.get<HistoryPage>(`${workdayApi}/history`, { page, per_page: 20, days: 30 }),
  });
  const widget = useQuery({
    queryKey: ["workday", "widget"],
    queryFn: () => api.get<Widget>(`${workdayApi}/widget`),
    refetchInterval: 60_000,
  });
  useLive("workday.", () => {
    void history.refetch();
    void widget.refetch();
  });

  const requestMissing = async (values: Values) => {
    const workDate = String(values.work_date);
    const startTime = `${workDate}T${String(values.start_time)}`;
    const endTime = values.end_time ? `${workDate}T${String(values.end_time)}` : null;
    await api.post(`${workdayApi}/corrections/request`, {
      entity_type: "AddWorkPeriod",
      work_date: workDate,
      start_time: startTime,
      end_time: endTime,
      notes: values.notes ? String(values.notes) : null,
      reason: String(values.reason ?? ""),
    });
    toast(t("Correction request submitted for review"));
    setFormKey((n) => n + 1);
    await client.invalidateQueries({ queryKey: ["workday"] });
  };

  const data = history.data;
  const todayWidget = widget.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("My attendance")}
        sub={t("Unified daily work, break, and absence records for compliance.")}
        actions={
          <>
            <LinkButton to="/workday/violations">{t("Working time limits")}</LinkButton>
            {me.user.is_admin && (
              <>
                <LinkButton to="/workday/corrections">{t("Attendance corrections")}</LinkButton>
                <LinkButton to="/workday/violations-admin">{t("Working time reviews")}</LinkButton>
              </>
            )}
          </>
        }
      />

      <ErrorBox error={history.error ?? widget.error} retry={() => { void history.refetch(); void widget.refetch(); }} />

      <Card title={t("Workday today")}>
        {widget.isPending && <Loading />}
        {todayWidget && (
          <Stack gap="small">
            <Row>
              {todayWidget.active_session ? (
                <Badge tone="good">{t("At work")}</Badge>
              ) : (
                <span className="muted">{t("Not at work")}</span>
              )}
              {todayWidget.break_active && <Badge tone="warn">{t("On a break")}</Badge>}
            </Row>
            <p className="muted">
              {t("At work today")}: <Hours hours={todayWidget.workday_today_hours} /> · {t("On projects")}: <Hours hours={todayWidget.today_hours} />
            </p>
            <Row>
              {todayWidget.active_session ? (
                <>
                  <Button small variant="danger" onClick={() => void actions.end()}>{t("End Workday")}</Button>
                  {todayWidget.break_active ? (
                    <Button small onClick={() => void actions.endBreak()}>{t("End Break")}</Button>
                  ) : (
                    <Button small onClick={() => void actions.startBreak()}>{t("Break")}</Button>
                  )}
                </>
              ) : (
                <Button small variant="primary" onClick={() => void actions.start()}>{t("Start Workday")}</Button>
              )}
            </Row>
          </Stack>
        )}
      </Card>

      <Card title={t("Request missing workday")}>
        <Stack gap="small">
          <p className="muted">
            {t("Forgot to press Start Workday? Submit the date and times you actually worked. An admin will review and apply the correction.")}
          </p>
          <Form
            key={formKey}
            fields={[
              { name: "work_date", label: t("Date"), type: "date", required: true },
              { name: "start_time", label: t("Start time"), type: "time", required: true },
              { name: "end_time", label: t("End time (optional)"), type: "time" },
              { name: "notes", label: t("Notes (optional)"), type: "text", placeholder: t("e.g. Forgot to clock in") },
              { name: "reason", label: t("Reason (required)"), type: "text", required: true, placeholder: t("Why is this correction needed?") },
            ]}
            values={{ work_date: day(0), start_time: "09:00", end_time: "", notes: "", reason: "" }}
            submitLabel={t("Submit correction request")}
            onSubmit={requestMissing}
          />
        </Stack>
      </Card>

      {data && data.my_corrections.length > 0 && (
        <Card title={t("My correction requests")}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Type")}</th>
                  <th scope="col">{t("Requested change")}</th>
                  <th scope="col">{t("Reason")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col">{t("Submitted")}</th>
                </tr>
              </thead>
              <tbody>
                {data.my_corrections.map((correction) => (
                  <tr key={correction.id}>
                    <td data-label={t("Date")}><DateText value={correction.work_date} /></td>
                    <td data-label={t("Type")}>{correctionTypeLabel(correction.entity_type)}</td>
                    <td data-label={t("Requested change")}><ChangeCell correction={correction} /></td>
                    <td data-label={t("Reason")}><Data>{correction.reason}</Data></td>
                    <td data-label={t("Status")}>
                      <Badge tone={correctionTone(correction.status)}>{correctionStatusLabel(correction.status)}</Badge>
                    </td>
                    <td data-label={t("Submitted")}><DateText value={correction.created_at} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}

      <Card title={t("Attendance records")}>
        {history.isPending && <Loading />}
        {data && data.records.length === 0 && (
          <EmptyState title={t("No attendance records yet.")} text={t("Start your workday to see the first record here.")} />
        )}
        {data && data.records.length > 0 && (
          <>
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Date")}</th>
                    <th scope="col">{t("Status")}</th>
                    <th scope="col">{t("Work periods")}</th>
                    <th scope="col">{t("Breaks")}</th>
                    <th scope="col" className="end">{t("Net work")}</th>
                    <th scope="col">{t("Warnings")}</th>
                    <th scope="col">{t("Actions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.records.map((record) => (
                    <tr key={record.id}>
                      <td data-label={t("Date")}><DateText value={record.work_date} weekday /></td>
                      <td data-label={t("Status")}>
                        <span>{statusLabel(record.status)}</span>
                        {record.leave_type_name && <span className="muted"> – <Data>{record.leave_type_name}</Data></span>}
                        {record.is_locked && <span> <Badge tone="warn">{t("Locked")}</Badge></span>}
                      </td>
                      <td data-label={t("Work periods")}>
                        {record.work_periods.length === 0 && <span className="muted">—</span>}
                        {record.work_periods.map((period) => (
                          <div key={period.id}>
                            <DateText value={period.start_time} /> –{" "}
                            {period.end_time ? <DateText value={period.end_time} /> : <span className="muted">{t("(active)")}</span>}
                          </div>
                        ))}
                      </td>
                      <td data-label={t("Breaks")}>
                        {record.breaks.length === 0 && <span className="muted">—</span>}
                        {record.breaks.map((brk) => (
                          <div key={brk.id}>
                            <DateText value={brk.start_time} /> –{" "}
                            {brk.end_time ? <DateText value={brk.end_time} /> : <span className="muted">{t("(active)")}</span>}
                          </div>
                        ))}
                      </td>
                      <td data-label={t("Net work")} className="end">
                        <Hours seconds={record.total_work_seconds} />
                      </td>
                      <td data-label={t("Warnings")}>
                        {record.warnings.length === 0 ? (
                          <span className="muted">—</span>
                        ) : (
                          record.warnings.map((warning) => (
                            <div key={warning.type} className="muted"><Data>{warning.message}</Data></div>
                          ))
                        )}
                      </td>
                      <td data-label={t("Actions")}>
                        {!record.is_locked &&
                          record.work_periods.map((period) => (
                            <div key={period.id}>
                              <Button small onClick={() => setEditing({ record, period })}>{t("Request change")}</Button>
                            </div>
                          ))}
                        {record.is_locked && <span className="muted">{t("Ask an administrator for a change.")}</span>}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {data.pages > 1 && (
              <nav className="row between pager" aria-label={t("Pages")}>
                <span />
                <span className="row">
                  <Button small disabled={!data.has_prev} onClick={() => setPage(data.prev_num ?? 1)}>{t("Previous")}</Button>
                  <span>{t("Page {page} of {pages}", { page: data.page, pages: data.pages })}</span>
                  <Button small disabled={!data.has_next} onClick={() => setPage(data.next_num ?? data.page + 1)}>{t("Next")}</Button>
                </span>
                <span />
              </nav>
            )}
          </>
        )}
      </Card>

      {data && (
        <Card title={t("Compliance rules")}>
          <Facts
            items={[
              [t("Attendance rules for compliance"), data.compliance.enabled ? t("Yes") : t("No")],
              [t("Standard daily hours"), <Hours hours={data.compliance.standard_daily_hours} />],
              [t("Standard weekly hours"), <Hours hours={data.compliance.standard_weekly_hours} />],
              [t("A break is needed after hours"), <Hours hours={data.compliance.break_after_hours} />],
              [t("Shortest break in minutes"), data.compliance.min_break_minutes],
              [t("Daily rest in hours"), <Hours hours={data.compliance.min_daily_rest_hours} />],
            ]}
          />
        </Card>
      )}

      {editing && (
        <PeriodDialog
          record={editing.record}
          period={editing.period}
          timeZone={timeZone}
          onClose={() => setEditing(null)}
        />
      )}
    </Stack>
  );
}
