import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  api,
  BarChart,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  Grid,
  Hours,
  Loading,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
  type Values,
} from "../../kit";
import type { OvertimeReply } from "./types/index.ts";

const OVERTIME_API = "/api/analytics/overtime";

export default function OvertimePage() {
  const [range, setRange] = useState("30");
  const query = useQuery({
    queryKey: ["timerules", "overtime", range],
    queryFn: () =>
      api.get<OvertimeReply>(
        OVERTIME_API,
        range === "ytd" ? { period: "ytd" } : { days: range },
      ),
  });
  const reply = query.data;
  const days = reply?.daily_breakdown ?? [];
  const users = reply?.users ?? [];

  return (
    <Stack gap="large">
      <PageHead
        title={t("Overtime")}
        sub={t("See normal, overtime and double time hours in a period")}
      />
      <Card>
        <Form
          fields={[
            {
              name: "range",
              label: t("Period"),
              type: "choice",
              required: true,
              options: [
                { value: "30", label: t("Last 30 days") },
                { value: "90", label: t("Last 90 days") },
                { value: "365", label: t("Last 12 months") },
                { value: "ytd", label: t("Year to date") },
              ],
            },
          ]}
          values={{ range }}
          submitLabel={t("Show")}
          noGuard
          onSubmit={(values: Values) => setRange(String(values.range ?? "30"))}
        />
      </Card>
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {reply && (
        <>
          <Grid min={11}>
            <StatTile label={t("Total Hours")} value={<Hours hours={reply.summary.total_hours} />} />
            <StatTile
              tone="good"
              label={t("Regular Hours")}
              value={<Hours hours={reply.summary.total_regular_hours} />}
            />
            <StatTile
              tone="warn"
              label={t("Overtime Hours")}
              value={<Hours hours={reply.summary.total_overtime_hours} />}
            />
            <StatTile
              tone="bad"
              label={t("Double Time Hours")}
              value={<Hours hours={reply.summary.total_double_time_hours} />}
            />
          </Grid>
          <Card title={t("Summary")}>
            <Facts
              items={[
                [t("Period"), <><DateText value={reply.start_date} /> – <DateText value={reply.end_date} /></>],
                [t("Overtime Percentage"), <span data-fmt="">{reply.summary.overtime_percentage}%</span>],
                [t("Undertime Hours"), <Hours hours={reply.summary.total_undertime_hours} />],
                [t("Days Under"), <Num value={reply.summary.days_under} />],
                [t("Weighted Hours"), <Hours hours={reply.summary.total_weighted_hours} />],
              ]}
            />
          </Card>
          {days.length > 0 && (
            <Card title={t("Overtime by Day")}>
              <BarChart
                label={t("Overtime by Day")}
                categories={days.map((d) => d.date)}
                series={[
                  { name: t("Regular"), values: days.map((d) => d.regular_hours) },
                  { name: t("Overtime"), values: days.map((d) => d.overtime_hours) },
                  { name: t("Double Time"), values: days.map((d) => d.double_time_hours) },
                ]}
                format={(value) => t("{hours} h", { hours: value })}
              />
            </Card>
          )}
          {days.length > 0 && (
            <Card title={t("Daily Breakdown")}>
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Date")}</th>
                      <th scope="col" className="end">{t("Regular")}</th>
                      <th scope="col" className="end">{t("Overtime")}</th>
                      <th scope="col" className="end">{t("Double Time")}</th>
                      <th scope="col" className="end">{t("Undertime")}</th>
                      <th scope="col" className="end">{t("Total")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {days.map((day) => (
                      <tr key={day.date}>
                        <td data-label={t("Date")}><DateText value={day.date} weekday /></td>
                        <td data-label={t("Regular")} className="end"><Hours hours={day.regular_hours} /></td>
                        <td data-label={t("Overtime")} className="end"><Hours hours={day.overtime_hours} /></td>
                        <td data-label={t("Double Time")} className="end"><Hours hours={day.double_time_hours} /></td>
                        <td data-label={t("Undertime")} className="end"><Hours hours={day.undertime_hours} /></td>
                        <td data-label={t("Total")} className="end"><Hours hours={day.total_hours} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </Card>
          )}
          <Card title={t("People")}>
            {users.length === 0 ? (
              <EmptyState
                title={t("No overtime in this period")}
                text={t("Log time to see the overtime of this period.")}
              />
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Person")}</th>
                      <th scope="col" className="end">{t("Regular")}</th>
                      <th scope="col" className="end">{t("Overtime")}</th>
                      <th scope="col" className="end">{t("Double Time")}</th>
                      <th scope="col" className="end">{t("Undertime")}</th>
                      <th scope="col" className="end">{t("Days with overtime")}</th>
                      <th scope="col" className="end">{t("Total")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {users.map((user) => (
                      <tr key={user.username}>
                        <td data-label={t("Person")}><Data>{user.username}</Data></td>
                        <td data-label={t("Regular")} className="end"><Hours hours={user.regular_hours} /></td>
                        <td data-label={t("Overtime")} className="end"><Hours hours={user.overtime_hours} /></td>
                        <td data-label={t("Double Time")} className="end"><Hours hours={user.double_time_hours} /></td>
                        <td data-label={t("Undertime")} className="end"><Hours hours={user.undertime_hours} /></td>
                        <td data-label={t("Days with overtime")} className="end"><Num value={user.days_with_overtime} /></td>
                        <td data-label={t("Total")} className="end"><Hours hours={user.total_hours} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
