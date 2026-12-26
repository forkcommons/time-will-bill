import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearchParams } from "react-router";
import {
  api,
  Card,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  Hours,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useCan,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { timeOffApi } from "./parts.tsx";
import type { BalancesReply, LeaveType, TimeOffRequest } from "./types/index.ts";

export default function NewRequest() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const [search] = useSearchParams();
  const preset = search.get("leave_type_id") ?? "";
  const [selected, setSelected] = useState(preset);

  const leaveTypes = useQuery({
    queryKey: ["time_off", "leave-types", "enabled"],
    queryFn: () => api.get<{ leave_types: LeaveType[] }>(`${timeOffApi}/leave-types`),
  });
  const balances = useQuery({
    queryKey: ["time_off", "balances"],
    queryFn: () => api.get<BalancesReply>(`${timeOffApi}/balances`),
  });
  const error = leaveTypes.error ?? balances.error;
  if (!leaveTypes.data || !balances.data) return error ? <ErrorBox error={error} /> : <Loading />;

  const types = leaveTypes.data.leave_types;
  const fields = (): Field[] => [
    {
      name: "leave_type_id",
      label: t("Leave type"),
      type: "choice",
      required: true,
      options: types.map((lt) => ({ value: String(lt.id), label: `${lt.name} (${lt.code})` })),
      placeholder: t("Select leave type"),
    },
    { name: "start_date", label: t("From"), type: "date", required: true },
    { name: "end_date", label: t("To"), type: "date", required: true },
    { name: "start_half_day", label: t("First day is a half day"), type: "switch" },
    { name: "end_half_day", label: t("Last day is a half day"), type: "switch" },
    {
      name: "requested_hours",
      label: t("Requested hours"),
      type: "hours",
      help: t("Leave empty to count the working days between the dates."),
    },
    { name: "comment", label: t("Comment"), type: "textarea" },
    { name: "submit", label: t("Submit for approval now"), type: "switch", help: t("If off, the request is saved as a draft.") },
  ];

  const submit = async (values: Values) => {
    const saved = await api.post<{ time_off_request: TimeOffRequest }>(`${timeOffApi}/requests`, values);
    toast(t("Time-off request created."));
    await client.invalidateQueries({ queryKey: ["time_off"] });
    await navigate(`/time-off/${saved.time_off_request.id}`);
  };

  const isOvertime = balances.data.overtime_leave_type_id !== null && selected === String(balances.data.overtime_leave_type_id);

  return (
    <Stack gap="large">
      <PageHead title={t("New time-off request")} back={{ to: "/time-off", label: t("Time off") }} />
      {types.length === 0 && (
        <Card>
          <EmptyState
            title={t("No leave types yet")}
            text={t("Ask an administrator to add leave types before you request time off.")}
          >
            {can("admin") && <LinkButton to="/time-off/leave-types/new" variant="primary">{t("New leave type")}</LinkButton>}
          </EmptyState>
        </Card>
      )}
      {types.length > 0 && (
        <Card>
          <Form
            fields={fields()}
            values={{ leave_type_id: preset, submit: true, start_half_day: false, end_half_day: false }}
            submitLabel={t("Submit request")}
            onCancel={() => void navigate("/time-off")}
            onChange={(v) => setSelected(String(v.leave_type_id ?? ""))}
            onSubmit={submit}
          >
            {isOvertime && (
              <Stack>
                <Facts items={[[t("Accumulated overtime (YTD)"), <Hours hours={balances.data.overtime_ytd_hours} />]]} />
                <p className="help">{t("You can ask for overtime leave up to the accumulated overtime.")}</p>
              </Stack>
            )}
          </Form>
        </Card>
      )}
    </Stack>
  );
}
