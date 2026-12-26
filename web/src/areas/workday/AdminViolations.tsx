import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Hours,
  Loading,
  PageHead,
  Stack,
  Tabs,
  t,
  useLive,
  useToast,
} from "../../kit";
import { workdayApi } from "./parts.tsx";
import type { AdminViolationList } from "./types/index.ts";

function statusLabel(status: string): string {
  switch (status) {
    case "pending":
      return t("Pending");
    case "submitted":
      return t("Submitted");
    case "acknowledged":
      return t("Acknowledged");
    default:
      return status;
  }
}

function statusTone(status: string) {
  if (status === "acknowledged") return "good" as const;
  if (status === "submitted") return "info" as const;
  return "warn" as const;
}

export default function AdminViolations() {
  const client = useQueryClient();
  const toast = useToast();
  const [status, setStatus] = useState("submitted");
  const query = useQuery({
    queryKey: ["workday", "admin-violations", status],
    queryFn: () => api.get<AdminViolationList>(`${workdayApi}/admin/violations`, { status }),
  });
  useLive("working_time_violation.", () => void query.refetch());
  const acknowledge = async (id: number) => {
    try {
      await api.post(`${workdayApi}/admin/violations/${id}/acknowledge`, {});
      toast(t("Violation acknowledged"));
      await client.invalidateQueries({ queryKey: ["workday"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };
  const items = query.data?.items ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Working time limit reviews")}
        sub={t("Review employee justifications for exceeded limits.")}
        back={{ to: "/workday", label: t("My attendance") }}
      />
      <Tabs
        label={t("Status")}
        value={status}
        onChange={setStatus}
        tabs={[
          { id: "submitted", label: t("Submitted") },
          { id: "pending", label: t("Pending") },
          { id: "acknowledged", label: t("Acknowledged") },
          { id: "all", label: t("All") },
        ]}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      <Card>
        {query.isPending && <Loading />}
        {query.data && items.length === 0 && (
          <EmptyState title={t("No records.")} text={t("Working time limit items with this status appear here.")} />
        )}
        {items.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("User")}</th>
                  <th scope="col">{t("Period")}</th>
                  <th scope="col" className="end">{t("Over")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col">{t("Justification")}</th>
                  <th scope="col" />
                </tr>
              </thead>
              <tbody>
                {items.map((violation) => (
                  <tr key={violation.id}>
                    <td data-label={t("User")}><Data>{violation.user_name ?? violation.username ?? String(violation.user_id)}</Data></td>
                    <td data-label={t("Period")}>
                      {violation.period_type === "daily" ? t("Daily limit") : t("Weekly limit")}{" "}
                      <DateText value={violation.period_start} />
                      {violation.period_end !== violation.period_start && (
                        <> – <DateText value={violation.period_end} /></>
                      )}
                    </td>
                    <td data-label={t("Over")} className="end">
                      +<Hours hours={violation.hours_over} />
                    </td>
                    <td data-label={t("Status")}>
                      <Badge tone={statusTone(violation.status)}>{statusLabel(violation.status)}</Badge>
                    </td>
                    <td data-label={t("Justification")}>
                      {violation.justification ? <Data>{violation.justification}</Data> : <span className="muted">—</span>}
                    </td>
                    <td data-label={t("Actions")}>
                      {violation.status === "submitted" && (
                        <Button small onClick={() => void acknowledge(violation.id)}>{t("Acknowledge")}</Button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </Stack>
  );
}
