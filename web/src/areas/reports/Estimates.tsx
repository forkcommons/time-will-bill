import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  Data,
  ErrorBox,
  Hours,
  Loading,
  PageHead,
  Stack,
  t,
  type Field,
  type Values,
} from "../../kit";
import {
  choiceOptions,
  ExportLinks,
  FilterCard,
  REPORTS_API,
  SavedViews,
  useAddressFilters,
  useOptions,
} from "./parts.tsx";
import type { EstimatesReport } from "./types/index.ts";

const KEYS = ["project_id"];

export default function EstimatesPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "estimates", query],
    queryFn: () => api.get<EstimatesReport>(`${REPORTS_API}/estimates-vs-actuals`, params),
  });
  const o = options.data;
  const fields: Field[] = o
    ? [{ name: "project_id", label: t("Project"), type: "choice", options: choiceOptions(o.projects) }]
    : [];
  const data = report.data;
  return (
    <Stack gap="large">
      <PageHead title={t("Estimates vs Actuals")} sub={t("Compare estimated hours on tasks and projects with time logged")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} onApply={(v: Values) => setFilters(v)} />
      <ErrorBox error={report.error ?? options.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Card title={t("By project")} actions={<ExportLinks base={`${REPORTS_API}/estimates-vs-actuals`} query={query} />}>
            {data.projects.length === 0 ? (
              <p className="muted">{t("No data")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col" className="end">{t("Estimated (h)")}</th>
                      <th scope="col" className="end">{t("Actual (h)")}</th>
                      <th scope="col" className="end">{t("Variance (h)")}</th>
                      <th scope="col" className="end">{t("Tasks")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.projects.map((p) => (
                      <tr key={p.project_id}>
                        <td data-label={t("Project")}><Data>{p.project_name}</Data></td>
                        <td data-label={t("Estimated (h)")} className="end">
                          {p.estimated_hours === null ? "—" : <Hours hours={p.estimated_hours} />}
                        </td>
                        <td data-label={t("Actual (h)")} className="end"><Hours hours={p.actual_hours} /></td>
                        <td data-label={t("Variance (h)")} className="end">
                          {p.variance_hours === null ? "—" : <Hours hours={p.variance_hours} />}
                        </td>
                        <td data-label={t("Tasks")} className="end"><span data-fmt="">{p.task_count}</span></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <Card title={t("By task")}>
            {data.tasks.length === 0 ? (
              <p className="muted">{t("No tasks")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Task")}</th>
                      <th scope="col" className="end">{t("Estimated (h)")}</th>
                      <th scope="col" className="end">{t("Actual (h)")}</th>
                      <th scope="col" className="end">{t("Variance (h)")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.tasks.map((task) => (
                      <tr key={task.task_id}>
                        <td data-label={t("Task")}><Data>{task.task_name}</Data></td>
                        <td data-label={t("Estimated (h)")} className="end">
                          {task.estimated_hours === null ? "—" : <Hours hours={task.estimated_hours} />}
                        </td>
                        <td data-label={t("Actual (h)")} className="end"><Hours hours={task.actual_hours} /></td>
                        <td data-label={t("Variance (h)")} className="end">
                          {task.variance_hours === null ? "—" : <Hours hours={task.variance_hours} />}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="estimates-vs-actuals" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
