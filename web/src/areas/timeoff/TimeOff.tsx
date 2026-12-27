import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  DataTable,
  DateText,
  EmptyState,
  ErrorBox,
  Facts,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  today,
  useCan,
  useLive,
  useMe,
  useSettings,
  type Page,
} from "../../kit";
import { HalfDayBadge, statusOptions, StatusBadge, timeOffApi } from "./parts.tsx";
import type { BalancesReply, LeaveType, TimeOffRequest } from "./types/index.ts";

interface UserChoice {
  id: number;
  username: string;
  name: string;
}

function HoursOrDash({ value }: { value: number | null }) {
  if (value === null) return <span className="muted">—</span>;
  return <Hours hours={value} />;
}

export default function TimeOff() {
  const me = useMe();
  const can = useCan();
  const settings = useSettings();
  const [asOf, setAsOf] = useState(() => today(String(settings.timezone ?? "")));
  const [userId, setUserId] = useState("");

  const users = useQuery({
    queryKey: ["users", "choices"],
    queryFn: () => api.get<{ items: UserChoice[] }>("/api/v1/users/choices"),
    enabled: me.user.is_admin,
  });
  const balances = useQuery({
    queryKey: ["time_off", "balances", asOf, userId],
    queryFn: () => api.get<BalancesReply>(`${timeOffApi}/balances`, { as_of: asOf, user_id: userId || null }),
  });
  const leaveTypes = useQuery({
    queryKey: ["time_off", "leave-types", "enabled"],
    queryFn: () => api.get<{ leave_types: LeaveType[] }>(`${timeOffApi}/leave-types`),
  });
  useLive("time_off.", () => {
    void balances.refetch();
    void leaveTypes.refetch();
  });

  const data = balances.data;
  const overtime = data?.overtime_leave_type_id;
  const isAdmin = can("admin");

  return (
    <Stack gap="large">
      <PageHead
        title={t("Time off")}
        sub={t("Ask for leave, see your balances and follow your requests.")}
        actions={
          <>
            {isAdmin && <LinkButton to="/time-off/leave-types">{t("Leave types")}</LinkButton>}
            {isAdmin && <LinkButton to="/time-off/holidays">{t("Holidays")}</LinkButton>}
            <LinkButton to="/time-off/new" variant="primary">{t("New request")}</LinkButton>
          </>
        }
      />

      <Card
        title={t("Leave balances")}
        actions={
          <Row>
            {me.user.is_admin && (
              <label className="filter">
                <span>{t("Person")}</span>
                <select value={userId} onChange={(e) => setUserId(e.target.value)}>
                  <option value="">{t("Me")}</option>
                  {users.data?.items.map((u) => (
                    <option key={u.id} value={String(u.id)}>{u.name}</option>
                  ))}
                </select>
              </label>
            )}
            <label className="filter">
              <span>{t("As of")}</span>
              <input type="date" value={asOf} onChange={(e) => setAsOf(e.target.value)} />
            </label>
          </Row>
        }
      >
        <Stack>
          <ErrorBox error={balances.error ?? leaveTypes.error} retry={() => void balances.refetch()} />
          {balances.isPending && <Loading />}
          {data && data.balances.length === 0 && (
            <EmptyState title={t("No leave types yet")} text={t("An administrator adds the leave types, for example Vacation or Sick leave.")}>
              {isAdmin && <LinkButton to="/time-off/leave-types/new" variant="primary">{t("New leave type")}</LinkButton>}
            </EmptyState>
          )}
          {data && data.balances.length > 0 && (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Type")}</th>
                    <th scope="col" className="end">{t("Allowance")}</th>
                    <th scope="col" className="end">{t("Accrued")}</th>
                    <th scope="col" className="end">{t("Carried over")}</th>
                    <th scope="col" className="end">{t("Used")}</th>
                    <th scope="col" className="end">{t("Remaining")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.balances.map((b) => (
                    <tr key={b.leave_type_id}>
                      <td data-label={t("Type")}><strong data-raw="">{b.leave_type_name}</strong></td>
                      <td data-label={t("Allowance")} className="end"><HoursOrDash value={b.allowance_hours} /></td>
                      <td data-label={t("Accrued")} className="end"><HoursOrDash value={b.accrued_hours} /></td>
                      <td data-label={t("Carried over")} className="end"><HoursOrDash value={b.carried_over_hours} /></td>
                      <td data-label={t("Used")} className="end"><HoursOrDash value={b.used_hours} /></td>
                      <td data-label={t("Remaining")} className="end"><HoursOrDash value={b.remaining_hours} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {data && overtime !== null && overtime !== undefined && (
            <Stack>
              <Facts items={[[t("Accumulated overtime (YTD)"), <Hours hours={data.overtime_ytd_hours} />]]} />
              {data.overtime_ytd_hours > 0 && (
                <div>
                  <LinkButton to={`/time-off/new?leave_type_id=${overtime}`} small>{t("Take as paid leave")}</LinkButton>
                </div>
              )}
            </Stack>
          )}
        </Stack>
      </Card>

      <Card
        title={t("Time-off requests")}
        actions={<LinkButton to="/time-off/new" variant="primary">{t("New request")}</LinkButton>}
      >
        <DataTable<TimeOffRequest>
          id="time_off_requests"
          load={(params) => api.get<Page<TimeOffRequest>>(`${timeOffApi}/requests`, params)}
          filters={[{ name: "status", label: t("Status"), options: statusOptions() }]}
          rowLink={(request) => `/time-off/${request.id}`}
          columns={[
            { id: "leave_type", label: t("Type"), sort: true, render: (r) => <span data-raw="">{r.leave_type ?? "—"}</span> },
            { id: "user_name", label: t("Person"), render: (r) => <span data-raw="">{r.user_name ?? "—"}</span> },
            {
              id: "start_date",
              label: t("Dates"),
              sort: true,
              render: (r) => (
                <>
                  <DateText value={r.start_date} /> – <DateText value={r.end_date} /> <HalfDayBadge request={r} />
                </>
              ),
            },
            {
              id: "requested_hours",
              label: t("Hours"),
              end: true,
              render: (r) => <HoursOrDash value={r.requested_hours} />,
            },
            { id: "status", label: t("Status"), sort: true, render: (r) => <StatusBadge status={r.status} /> },
          ]}
          empty={{
            title: t("No time-off requests yet"),
            text: t("Ask for time off with a leave type and the days you need."),
            action: <LinkButton to="/time-off/new" variant="primary">{t("New request")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
