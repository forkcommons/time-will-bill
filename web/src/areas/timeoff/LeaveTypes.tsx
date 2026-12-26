import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  EmptyState,
  ErrorBox,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useToast,
} from "../../kit";
import { timeOffApi } from "./parts.tsx";
import type { LeaveType, LeaveTypesReply } from "./types/index.ts";

function HoursOrDash({ value }: { value: number | null }) {
  if (value === null) return <span className="muted">—</span>;
  return <Hours hours={value} />;
}

export default function LeaveTypes() {
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState<LeaveType | null>(null);
  const query = useQuery({
    queryKey: ["time_off", "leave-types", "all"],
    queryFn: () => api.get<LeaveTypesReply>(`${timeOffApi}/leave-types`, { enabled_only: false }),
  });
  useLive("time_off.", () => void query.refetch());

  const remove = async () => {
    if (!asking) return;
    await api.del(`${timeOffApi}/leave-types/${asking.id}`);
    toast(t("Leave type deleted."));
    await client.invalidateQueries({ queryKey: ["time_off"] });
  };

  const add = <LinkButton to="/time-off/leave-types/new" variant="primary">{t("New leave type")}</LinkButton>;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Leave types")}
        sub={t("The kinds of leave a person can ask for, with their allowance, accrual and carry-over.")}
        back={{ to: "/time-off", label: t("Time off") }}
        actions={add}
      />
      <Card>
        <ErrorBox error={query.error} retry={() => void query.refetch()} />
        {query.isPending && <Loading />}
        {query.data && query.data.leave_types.length === 0 && (
          <EmptyState title={t("No leave types yet")} text={t("Add a leave type, for example Vacation or Sick leave.")}>
            {add}
          </EmptyState>
        )}
        {query.data && query.data.leave_types.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Name")}</th>
                  <th scope="col">{t("Paid")}</th>
                  <th scope="col" className="end">{t("Annual allowance")}</th>
                  <th scope="col" className="end">{t("Accrual")}</th>
                  <th scope="col">{t("Carry-over")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col"><span className="muted">{t("Actions")}</span></th>
                </tr>
              </thead>
              <tbody>
                {query.data.leave_types.map((lt) => (
                  <tr key={lt.id}>
                    <td data-label={t("Name")}>
                      <strong data-raw="">{lt.name}</strong>{" "}
                      <span className="muted" data-raw="">{lt.code}</span>
                    </td>
                    <td data-label={t("Paid")}>
                      <Badge tone={lt.is_paid ? "good" : "neutral"}>{lt.is_paid ? t("Paid") : t("Unpaid")}</Badge>
                    </td>
                    <td data-label={t("Annual allowance")} className="end"><HoursOrDash value={lt.annual_allowance_hours} /></td>
                    <td data-label={t("Accrual")} className="end">
                      {lt.accrual_hours_per_month === null ? (
                        <span className="muted">—</span>
                      ) : (
                        <>
                          <Hours hours={lt.accrual_hours_per_month} /> <span className="muted">{t("per month")}</span>
                        </>
                      )}
                    </td>
                    <td data-label={t("Carry-over")}>
                      {lt.carryover_max_hours === null ? (
                        <span className="muted">—</span>
                      ) : (
                        <>
                          <Hours hours={lt.carryover_max_hours} />
                          {lt.carryover_expiry && (
                            <div className="muted">{t("Until {date}", { date: lt.carryover_expiry })}</div>
                          )}
                        </>
                      )}
                    </td>
                    <td data-label={t("Status")}>
                      <Badge tone={lt.enabled ? "good" : "neutral"}>{lt.enabled ? t("Enabled") : t("Disabled")}</Badge>
                    </td>
                    <td data-label={t("Actions")}>
                      <Row>
                        <LinkButton to={`/time-off/leave-types/${lt.id}/edit`} small>{t("Edit")}</LinkButton>
                        <Button small variant="danger" onClick={() => setAsking(lt)}>{t("Delete")}</Button>
                      </Row>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <ConfirmDelete
        open={asking !== null}
        title={t("Delete leave type")}
        lost={t("The leave type is deleted. A leave type that has requests cannot be deleted.")}
        onClose={() => setAsking(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
