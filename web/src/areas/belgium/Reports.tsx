import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  ApiError,
  api,
  Badge,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Form,
  Hours,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useMe,
  withParams,
  type Field,
  type Values,
} from "../../kit";
import { currentWeek, statusLabel, periodStatusLabel } from "./parts.ts";
import type { AuditEvent, BelgiumRow, LaborRow, Preset } from "./types/index.ts";

interface AttendanceReply {
  success: boolean;
  data: { rows: BelgiumRow[]; count: number };
}

interface LaborReply {
  meta: { preset_id: string; preset_name: string; start_date: string; end_date: string; weekly_threshold?: number };
  rows: (LaborRow | BelgiumRow)[];
  count: number;
}

interface AuditReply {
  audit_events: AuditEvent[];
}

interface LockedPeriod {
  id: number;
  user_id: number;
  period_type: string;
  period_start: string;
  period_end: string;
  status: string;
  closed_at: string | null;
  closed_by: number | null;
  close_reason: string | null;
  username?: string | null;
}

interface LockedReply {
  locked_periods: LockedPeriod[];
}

interface Filter {
  start_date: string;
  end_date: string;
  user_id: number | null;
}

interface LaborFilter extends Filter {
  preset_id: string;
  weekly_threshold: number | null;
  overages_only: boolean;
}

function userOption(value: number | null, label?: string | null) {
  return value === null ? null : { value, label: label ?? `${t("User")} #${value}` };
}

function filterParams(filter: Filter) {
  return {
    start_date: filter.start_date,
    end_date: filter.end_date,
    user_id: filter.user_id,
  };
}

function userField(): Field {
  return {
    name: "user_id",
    label: t("Person"),
    type: "search",
    help: t("Leave empty for everyone."),
    load: async (query: string) => {
      const reply = await api.get<{ users: { id: number; username: string; name?: string }[] }>(
        "/api/v1/users/choices",
        { q: query },
      );
      return reply.users.map((u) => ({ value: u.id, label: u.name || u.username }));
    },
  };
}

function filterFields(admin: boolean): Field[] {
  const fields: Field[] = [
    { name: "start_date", label: t("Start date"), type: "date", required: true },
    { name: "end_date", label: t("End date"), type: "date", required: true },
  ];
  if (admin) fields.push(userField());
  return fields;
}

function AttendanceTable({ rows }: { rows: BelgiumRow[] }) {
  if (rows.length === 0) {
    return (
      <EmptyState
        title={t("No attendance records in this range")}
        text={t("Pick another date range, or wait until a workday is closed.")}
      />
    );
  }
  return (
    <div className="table-wrap">
      <table className="cards">
        <thead>
          <tr>
            <th scope="col">{t("Date")}</th>
            <th scope="col">{t("Person")}</th>
            <th scope="col">{t("Status")}</th>
            <th scope="col">{t("Net hours")}</th>
            <th scope="col">{t("Break")}</th>
            <th scope="col">{t("Daily rest")}</th>
            <th scope="col">{t("Overtime")}</th>
            <th scope="col">{t("Corrections")}</th>
            <th scope="col">{t("Locked")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={`${row.user_id}-${row.work_date}`}>
              <td data-label={t("Date")}>
                <DateText value={row.work_date} />
              </td>
              <td data-label={t("Person")}>
                <Data>{row.display_name || row.username}</Data>
                {row.absence_type && (
                  <>
                    {" "}
                    <Badge tone="info">
                      <Data>{row.absence_type}</Data>
                    </Badge>
                  </>
                )}
              </td>
              <td data-label={t("Status")} style={{ whiteSpace: "nowrap" }}>{statusLabel(row.status)}</td>
              <td data-label={t("Net hours")}>
                <Hours hours={row.net_work_hours} />
              </td>
              <td data-label={t("Break")}>
                <Hours hours={row.break_hours} />
              </td>
              <td data-label={t("Daily rest")}>
                {row.daily_rest_hours === null ? (
                  <span className="muted">—</span>
                ) : (
                  <Hours hours={row.daily_rest_hours} />
                )}
              </td>
              <td data-label={t("Overtime")}>
                <Hours hours={row.overtime_hours} />
              </td>
              <td data-label={t("Corrections")}>
                <Num value={row.correction_count} />
              </td>
              <td data-label={t("Locked")}>
                {row.locked === "yes" ? (
                  <Badge tone="warn">{t("Yes")}</Badge>
                ) : (
                  <span className="muted">{t("No")}</span>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function LaborTable({ rows }: { rows: LaborRow[] }) {
  if (rows.length === 0) {
    return (
      <EmptyState
        title={t("No records in range")}
        text={t("Pick another date range, a different preset, or turn off overages only.")}
      />
    );
  }
  return (
    <div className="table-wrap">
      <table className="cards">
        <thead>
          <tr>
            <th scope="col">{t("Person")}</th>
            <th scope="col">{t("Week")}</th>
            <th scope="col">{t("Total hours")}</th>
            <th scope="col">{t("Threshold")}</th>
            <th scope="col">{t("Regular hours")}</th>
            <th scope="col">{t("Overtime")}</th>
            <th scope="col">{t("Over limit")}</th>
            <th scope="col">{t("Earning code")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={`${row.user_id}-${row.week_year}-${row.week_number}`}>
              <td data-label={t("Person")}>
                <Data>{row.display_name || row.username}</Data>
              </td>
              <td data-label={t("Week")}>
                <DateText value={row.week_start} /> – <DateText value={row.week_end} />
                <span className="muted">
                  {" "}({t("Week {number}", { number: row.week_number })})
                </span>
              </td>
              <td data-label={t("Total hours")}>
                <Hours hours={row.total_hours} />
              </td>
              <td data-label={t("Threshold")}>
                <Hours hours={row.weekly_threshold} />
              </td>
              <td data-label={t("Regular hours")}>
                <Hours hours={row.regular_hours} />
              </td>
              <td data-label={t("Overtime")}>
                <Hours hours={row.overtime_hours} />
              </td>
              <td data-label={t("Over limit")}>
                {row.over_limit === "yes" ? (
                  <Badge tone="warn">{t("Yes")}</Badge>
                ) : (
                  <span className="muted">{t("No")}</span>
                )}
              </td>
              <td data-label={t("Earning code")}>
                <Data>{row.earning_code}</Data>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export default function Reports() {
  const me = useMe();
  const admin = me.user.is_admin;
  const week = currentWeek();
  const [filter, setFilter] = useState<Filter>({ ...week, user_id: null });
  const [laborFilter, setLaborFilter] = useState<LaborFilter>({
    ...week,
    preset_id: "belgium-attendance",
    user_id: null,
    weekly_threshold: null,
    overages_only: false,
  });

  const presets = useQuery({
    queryKey: ["belgium", "labor-presets"],
    queryFn: () => api.get<{ presets: Preset[] }>("/api/v1/reports/labor-compliance"),
  });

  const attendance = useQuery({
    queryKey: ["belgium", "attendance", filter],
    queryFn: () =>
      api.get<AttendanceReply>("/api/v1/reports/compliance/belgium-attendance", filterParams(filter)),
  });

  const locked = useQuery({
    queryKey: ["belgium", "locked", filter.start_date, filter.end_date],
    queryFn: () =>
      api.get<LockedReply>("/api/v1/reports/compliance/locked-periods", {
        start_date: filter.start_date,
        end_date: filter.end_date,
      }),
    retry: false,
  });
  const canApprove = locked.isSuccess;
  const denied = locked.error instanceof ApiError && locked.error.status === 403;

  const audit = useQuery({
    queryKey: ["belgium", "audit", filter],
    enabled: canApprove,
    queryFn: () =>
      api.get<AuditReply>("/api/v1/reports/compliance/audit-events", {
        start_date: filter.start_date,
        end_date: filter.end_date,
        user_id: admin ? filter.user_id : undefined,
      }),
  });

  const labor = useQuery({
    queryKey: ["belgium", "labor", laborFilter],
    queryFn: () =>
      api.get<LaborReply>(`/api/v1/reports/labor-compliance/${laborFilter.preset_id}`, {
        start_date: laborFilter.start_date,
        end_date: laborFilter.end_date,
        user_id: laborFilter.user_id,
        weekly_threshold: laborFilter.weekly_threshold,
        overages_only: laborFilter.overages_only ? "true" : undefined,
      }),
  });

  const laborFields = (): Field[] => {
    const list = presets.data?.presets ?? [];
    const fields: Field[] = [
      {
        name: "preset_id",
        label: t("Preset"),
        type: "choice",
        required: true,
        options: list.map((p) => ({ value: p.id, label: p.name })),
      },
      { name: "start_date", label: t("Start date"), type: "date", required: true },
      { name: "end_date", label: t("End date"), type: "date", required: true },
    ];
    if (admin) fields.push(userField());
    fields.push(
      {
        name: "weekly_threshold",
        label: t("Weekly threshold in hours"),
        type: "number",
        help: t("Leave empty for the threshold of the office and the preset."),
        showIf: (values: Values) => values.preset_id !== "belgium-attendance",
      },
      {
        name: "overages_only",
        label: t("Only weeks over the threshold"),
        type: "switch",
        showIf: (values: Values) => values.preset_id !== "belgium-attendance",
      },
    );
    return fields;
  };

  const submitFilter = (values: Values) => {
    const user = values.user_id as { value?: number } | null | undefined;
    setFilter({
      start_date: String(values.start_date),
      end_date: String(values.end_date),
      user_id: admin ? (user?.value ?? null) : null,
    });
  };

  const submitLabor = (values: Values) => {
    const user = values.user_id as { value?: number } | null | undefined;
    const rawThreshold = values.weekly_threshold;
    const threshold =
      rawThreshold === null || rawThreshold === undefined || String(rawThreshold).trim() === ""
        ? null
        : Number(rawThreshold);
    setLaborFilter({
      preset_id: String(values.preset_id),
      start_date: String(values.start_date),
      end_date: String(values.end_date),
      user_id: admin ? (user?.value ?? null) : null,
      weekly_threshold: threshold,
      overages_only: Boolean(values.overages_only),
    });
  };

  const attendanceCsv = withParams(
    "/api/v1/reports/compliance/belgium-attendance.csv",
    filterParams(filter),
  );
  const auditCsv = withParams("/api/v1/reports/compliance/audit-events.csv", {
    start_date: filter.start_date,
    end_date: filter.end_date,
    user_id: admin ? filter.user_id : undefined,
  });
  const lockedCsv = withParams("/api/v1/reports/locked-periods.csv", {
    start_date: filter.start_date,
    end_date: filter.end_date,
  });
  const laborCsv = withParams(`/api/v1/reports/labor-compliance/${laborFilter.preset_id}`, {
    start_date: laborFilter.start_date,
    end_date: laborFilter.end_date,
    user_id: laborFilter.user_id,
    weekly_threshold: laborFilter.weekly_threshold,
    overages_only: laborFilter.overages_only ? "true" : undefined,
    format: "csv",
  });

  const attendanceRows = attendance.data?.data.rows ?? [];
  const laborRows = labor.data?.rows ?? [];
  const isAttendancePreset = laborFilter.preset_id === "belgium-attendance";

  return (
    <Stack gap="large">
      <PageHead
        title={t("Attendance reports")}
        sub={t("Attendance, weekly hours and compliance exports for the Belgian work rules")}
      />

      <Card title={t("Belgium attendance report")}>
        <Stack>
          <Form
            fields={filterFields(admin)}
            values={{ start_date: filter.start_date, end_date: filter.end_date, user_id: userOption(filter.user_id) }}
            submitLabel={t("Show report")}
            noGuard
            onSubmit={submitFilter}
          />
          <ErrorBox error={attendance.error} retry={() => void attendance.refetch()} />
          {attendance.isPending && <Loading />}
          {attendance.data && <AttendanceTable rows={attendanceRows} />}
          <div className="row">
            {canApprove && (
              <a className="btn" href={attendanceCsv} download>
                {t("Belgium Attendance CSV")}
              </a>
            )}
          </div>
        </Stack>
      </Card>

      <Card title={t("Labor compliance export")}>
        <Stack>
          <ErrorBox error={presets.error ?? labor.error} retry={() => void labor.refetch()} />
          {presets.isPending && <Loading />}
          {presets.data && (
            <Form
              fields={laborFields()}
              values={{
                preset_id: laborFilter.preset_id,
                start_date: laborFilter.start_date,
                end_date: laborFilter.end_date,
                user_id: userOption(laborFilter.user_id),
                weekly_threshold: laborFilter.weekly_threshold ?? "",
                overages_only: laborFilter.overages_only,
              }}
              submitLabel={t("Show export")}
              noGuard
              onSubmit={submitLabor}
            />
          )}
          {labor.isPending && <Loading />}
          {labor.data && (
            <>
              {isAttendancePreset ? (
                <AttendanceTable rows={laborRows as BelgiumRow[]} />
              ) : (
                <LaborTable rows={laborRows as LaborRow[]} />
              )}
              <div className="row">
                <a className="btn" href={laborCsv} download>
                  {t("Labor compliance CSV")}
                </a>
              </div>
            </>
          )}
        </Stack>
      </Card>

      {canApprove && (
        <Card
          title={t("Compliance audit events")}
          actions={
            <a className="btn quiet" href={auditCsv} download>
              {t("Audit Events CSV")}
            </a>
          }
        >
          <Stack>
            <ErrorBox error={audit.error} retry={() => void audit.refetch()} />
            {audit.isPending && <Loading />}
            {audit.data && audit.data.audit_events.length === 0 && (
              <EmptyState
                title={t("No audit events in this range")}
                text={t("Choose another date range to see the attendance changes.")}
              />
            )}
            {audit.data && audit.data.audit_events.length > 0 && (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("When")}</th>
                      <th scope="col">{t("Action")}</th>
                      <th scope="col">{t("Type")}</th>
                      <th scope="col">{t("Name")}</th>
                      <th scope="col">{t("Description")}</th>
                      <th scope="col">{t("Reason")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {audit.data.audit_events.map((event) => (
                      <tr key={event.id}>
                        <td data-label={t("When")}>
                          <DateText value={event.created_at} />
                        </td>
                        <td data-label={t("Action")} style={{ whiteSpace: "nowrap" }}>
                          <Data>{event.action}</Data>
                        </td>
                        <td data-label={t("Type")}>
                          <span style={{ whiteSpace: "nowrap" }}><Data>{event.entity_type}</Data> <Num value={event.entity_id} /></span>
                        </td>
                        <td data-label={t("Name")}>
                          {event.entity_name ? <Data>{event.entity_name}</Data> : <span className="muted">—</span>}
                        </td>
                        <td data-label={t("Description")}>
                          {event.change_description ? <Data>{event.change_description}</Data> : <span className="muted">—</span>}
                        </td>
                        <td data-label={t("Reason")}>
                          {event.reason ? <Data>{event.reason}</Data> : <span className="muted">—</span>}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Stack>
        </Card>
      )}

      {canApprove && (
        <Card
          title={t("Locked periods")}
          actions={
            <div className="row">
              <a className="btn quiet" href={lockedCsv} download>
                {t("Locked Periods CSV")}
              </a>
              <LinkButton to="/timesheet-periods" small>
                {t("Timesheet Periods")}
              </LinkButton>
            </div>
          }
        >
          <Stack>
            <ErrorBox error={locked.error} retry={() => void locked.refetch()} />
            {locked.isPending && <Loading />}
            {locked.data && locked.data.locked_periods.length === 0 && (
              <EmptyState
                title={t("No locked periods")}
                text={t("Closed timesheet periods appear here.")}
              />
            )}
            {locked.data && locked.data.locked_periods.length > 0 && (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Person")}</th>
                      <th scope="col">{t("Type")}</th>
                      <th scope="col">{t("From")}</th>
                      <th scope="col">{t("To")}</th>
                      <th scope="col">{t("Status")}</th>
                      <th scope="col">{t("Closed")}</th>
                      <th scope="col">{t("Reason")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {locked.data.locked_periods.map((period) => (
                      <tr key={period.id}>
                        <td data-label={t("Person")}>
                          {period.username ? <Data>{period.username}</Data> : <Num value={period.user_id} />}
                        </td>
                        <td data-label={t("Type")}>
                          <Data>{period.period_type}</Data>
                        </td>
                        <td data-label={t("From")}>
                          <DateText value={period.period_start} />
                        </td>
                        <td data-label={t("To")}>
                          <DateText value={period.period_end} />
                        </td>
                        <td data-label={t("Status")}>{periodStatusLabel(period.status)}</td>
                        <td data-label={t("Closed")}>
                          {period.closed_at ? <DateText value={period.closed_at} /> : <span className="muted">—</span>}
                        </td>
                        <td data-label={t("Reason")}>
                          {period.close_reason ? <Data>{period.close_reason}</Data> : <span className="muted">—</span>}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            <div className="row">
              <LinkButton to="/workday/corrections" small>
                {t("Attendance corrections")}
              </LinkButton>
              <LinkButton to="/workday/violations-admin" small>
                {t("Working time reviews")}
              </LinkButton>
            </div>
          </Stack>
        </Card>
      )}

      {denied && (
        <p className="muted">
          {t("Audit events, locked periods and the full attendance CSV are for approvers and administrators.")}
        </p>
      )}
    </Stack>
  );
}
