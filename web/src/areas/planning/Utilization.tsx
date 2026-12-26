import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  addDays,
  api,
  BarChart,
  Card,
  Data,
  EmptyState,
  ErrorBox,
  Form,
  Grid,
  Hours,
  LineChart,
  Loading,
  PageHead,
  Progress,
  Row,
  Stack,
  StatTile,
  t,
  today,
  useMe,
  useSettings,
  type Values,
} from "../../kit";
import type { CapacityReply, HoursForecast, OrgUtilizationForecast, UtilizationReport } from "./types/index.ts";

interface Filters {
  start_date: string;
  end_date: string;
  group_by: string;
  user_ids: number[];
}

function utilizationUrl(filters: Filters, extra?: Record<string, string>): string {
  const query = new URLSearchParams({
    start_date: filters.start_date,
    end_date: filters.end_date,
    group_by: filters.group_by,
    ...extra,
  });
  for (const id of filters.user_ids) query.append("user_id", String(id));
  return `/api/v1/reports/utilization?${query.toString()}`;
}

function UtilizationReportCard({ initial }: { initial: Filters }) {
  const [filters, setFilters] = useState(initial);
  const query = useQuery({
    queryKey: ["planning", "utilization", filters],
    queryFn: () => api.get<UtilizationReport>(utilizationUrl(filters)),
  });
  const report = query.data;
  const fields = [
    { name: "start_date", label: t("Start Date"), type: "date" as const, required: true },
    { name: "end_date", label: t("End Date"), type: "date" as const, required: true },
    {
      name: "group_by",
      label: t("Group by"),
      type: "choice" as const,
      required: true,
      options: [
        { value: "user", label: t("User") },
        { value: "project", label: t("Project") },
      ],
    },
    ...(report?.can_view_all
      ? [
          {
            name: "user_ids",
            label: t("Users"),
            type: "multi" as const,
            options: report.users.map((person) => ({ value: String(person.id), label: person.name })),
          },
        ]
      : []),
  ];
  const apply = (values: Values) => {
    setFilters({
      start_date: String(values.start_date ?? ""),
      end_date: String(values.end_date ?? ""),
      group_by: String(values.group_by ?? "user"),
      user_ids: Array.isArray(values.user_ids) ? (values.user_ids as (string | number)[]).map(Number) : [],
    });
  };
  const exportUrl = utilizationUrl(filters, { export: "csv" });
  return (
    <Card
      title={t("Utilization Report")}
      actions={
        <a className="btn quiet" href={exportUrl} download>
          {t("Export CSV")}
        </a>
      }
    >
      <Stack gap="large">
        <ErrorBox error={query.error} retry={() => void query.refetch()} />
        {query.isPending && <Loading />}
        {report && (
          <>
            <Grid min={11}>
              <StatTile label={t("Avg utilization")} value={<span data-fmt="">{report.avg_rate}%</span>} hint={t("Selected period")} />
              <StatTile label={t("Billable hours")} value={<Hours hours={report.billable_hours} />} hint={t("Selected period")} />
              <StatTile label={t("Non-billable hours")} value={<Hours hours={report.non_billable_hours} />} hint={t("Selected period")} />
              <StatTile label={t("Total hours")} value={<Hours hours={report.total_hours} />} hint={t("Selected period")} />
            </Grid>
            <Form
              key={JSON.stringify(filters) + String(fields.length)}
              fields={fields}
              values={{
                start_date: filters.start_date,
                end_date: filters.end_date,
                group_by: filters.group_by,
                user_ids: filters.user_ids.map(String),
              }}
              submitLabel={t("Apply")}
              onSubmit={apply}
              noGuard
            />
            {report.rows.length > 0 && (
              <BarChart
                label={t("Utilization %")}
                categories={report.rows.map((row) => row.name)}
                series={[{ name: t("Utilization %"), values: report.rows.map((row) => Number(row.utilization_rate)) }]}
                format={(value) => `${value}%`}
              />
            )}
            {report.rows.length === 0 ? (
              <EmptyState title={t("No time entries in this period.")} text={t("Choose another period or log time first.")} />
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Name")}</th>
                      <th scope="col" className="end">{t("Billable")}</th>
                      <th scope="col" className="end">{t("Non-billable")}</th>
                      <th scope="col" className="end">{t("Total")}</th>
                      <th scope="col">{t("Utilization")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {report.rows.map((row) => (
                      <tr key={`${row.id ?? "none"}-${row.name}`}>
                        <td data-label={t("Name")}><Data>{row.name}</Data></td>
                        <td data-label={t("Billable")} className="end"><Hours hours={row.billable_hours} /></td>
                        <td data-label={t("Non-billable")} className="end"><Hours hours={row.non_billable_hours} /></td>
                        <td data-label={t("Total")} className="end"><Hours hours={row.total_hours} /></td>
                        <td data-label={t("Utilization")}>
                          <Row>
                            <Progress value={Number(row.utilization_rate)} label={t("Utilization")} />
                            <span data-fmt="">{row.utilization_rate}%</span>
                          </Row>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </>
        )}
      </Stack>
    </Card>
  );
}

function CapacityCard({ initial }: { initial: { start_date: string; end_date: string } }) {
  const [range, setRange] = useState(initial);
  const query = useQuery({
    queryKey: ["planning", "capacity", range],
    queryFn: () => api.get<CapacityReply>("/api/v1/reports/capacity", range),
  });
  const csv = `/api/v1/reports/capacity.csv?${new URLSearchParams(range).toString()}`;
  const rows = query.data?.capacity ?? [];
  return (
    <Card
      title={t("Capacity")}
      actions={
        <a className="btn quiet" href={csv} download>
          {t("Export CSV")}
        </a>
      }
    >
      <Stack>
        <ErrorBox error={query.error} retry={() => void query.refetch()} />
        <Form
          key={JSON.stringify(range)}
          fields={[
            { name: "start_date", label: t("Start Date"), type: "date", required: true },
            { name: "end_date", label: t("End Date"), type: "date", required: true },
          ]}
          values={range}
          submitLabel={t("Apply")}
          onSubmit={(values) => setRange({ start_date: String(values.start_date ?? ""), end_date: String(values.end_date ?? "") })}
          noGuard
        />
        {query.isPending && <Loading />}
        {query.data && rows.length === 0 && (
          <EmptyState title={t("No capacity data")} text={t("Choose a period with working days.")} />
        )}
        {rows.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Person")}</th>
                  <th scope="col" className="end">{t("Expected")}</th>
                  <th scope="col" className="end">{t("Allocated")}</th>
                  <th scope="col" className="end">{t("Time off")}</th>
                  <th scope="col" className="end">{t("Available")}</th>
                  <th scope="col">{t("Utilization")}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((row) => (
                  <tr key={row.user_id}>
                    <td data-label={t("Person")}><Data>{row.username}</Data></td>
                    <td data-label={t("Expected")} className="end"><Hours hours={row.expected_hours} /></td>
                    <td data-label={t("Allocated")} className="end"><Hours hours={row.allocated_hours} /></td>
                    <td data-label={t("Time off")} className="end"><Hours hours={row.time_off_hours} /></td>
                    <td data-label={t("Available")} className="end"><Hours hours={row.available_hours} /></td>
                    <td data-label={t("Utilization")}>
                      <Row>
                        <Progress value={Number(row.utilization_pct)} label={t("Utilization")} />
                        <span data-fmt="">{row.utilization_pct}%</span>
                      </Row>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Stack>
    </Card>
  );
}

function OrgForecastCard() {
  const query = useQuery({
    queryKey: ["planning", "org-forecast"],
    queryFn: () => api.get<OrgUtilizationForecast>("/api/v1/analytics/org-forecast", { days: 90, forecast_weeks: 6 }),
  });
  const data = query.data;
  return (
    <Card title={t("Organization utilization forecast")}>
      <Stack>
        <ErrorBox error={query.error} retry={() => void query.refetch()} />
        {query.isPending && <Loading />}
        {data && (
          <>
            <Grid min={11}>
              <StatTile label={t("Historical billable ratio")} value={<span data-fmt="">{data.historical_billable_ratio}%</span>} />
              <StatTile label={t("Average weekly hours")} value={<Hours hours={data.avg_weekly_hours} />} />
            </Grid>
            {data.projected_billable_hours_per_week.length > 0 && (
              <BarChart
                label={t("Projected billable hours per week")}
                categories={data.projected_billable_hours_per_week.map((_, i) => t("Week {n}", { n: i + 1 }))}
                series={[
                  {
                    name: t("Billable hours per week"),
                    values: data.projected_billable_hours_per_week.map(Number),
                  },
                ]}
              />
            )}
          </>
        )}
      </Stack>
    </Card>
  );
}

function HoursForecastCard() {
  const query = useQuery({
    queryKey: ["planning", "hours-forecast"],
    queryFn: () => api.get<HoursForecast>("/api/v1/analytics/hours-forecast", { days: 30, forecast_days: 7 }),
  });
  const data = query.data;
  return (
    <Card title={t("Hours forecast")}>
      <Stack>
        <ErrorBox error={query.error} retry={() => void query.refetch()} />
        {query.isPending && <Loading />}
        {data && (
          <>
            <Grid min={11}>
              <StatTile label={t("Average daily hours")} value={<Hours hours={data.avg_daily_hours} />} />
            </Grid>
            <LineChart
              label={t("Logged hours per day")}
              categories={data.historical.labels.map((label) => label.slice(5))}
              series={[{ name: t("Logged hours"), values: data.historical.data.map(Number) }]}
            />
            {data.forecast.data.length > 0 && (
              <BarChart
                label={t("Forecasted hours per day")}
                categories={data.forecast.labels.map((label) => label.slice(5))}
                series={[{ name: t("Forecast"), values: data.forecast.data.map(Number) }]}
              />
            )}
          </>
        )}
      </Stack>
    </Card>
  );
}

export default function UtilizationPage() {
  const settings = useSettings();
  const me = useMe();
  const end = today(settings.timezone);
  const start = addDays(end, -30);
  const seeForecasts = me.user.is_admin && me.modules.includes("analytics");
  return (
    <Stack gap="large">
      <PageHead title={t("Utilization Report")} sub={t("Billable hours as a share of time tracked")} />
      <UtilizationReportCard initial={{ start_date: start, end_date: end, group_by: "user", user_ids: [] }} />
      <CapacityCard initial={{ start_date: start, end_date: end }} />
      {seeForecasts && (
        <Grid min={24}>
          <OrgForecastCard />
          <HoursForecastCard />
        </Grid>
      )}
    </Stack>
  );
}
