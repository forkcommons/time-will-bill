import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, t, useToast, type Field, type Values } from "../../kit";
import { timeOffApi } from "./parts.tsx";
import type { LeaveType } from "./types/index.ts";

const fields = (): Field[] => [
  { name: "name", label: t("Name"), type: "text", required: true, maxLength: 120, placeholder: t("For example: Vacation") },
  {
    name: "code",
    label: t("Code"),
    type: "text",
    required: true,
    maxLength: 40,
    help: t("A short name for the program, for example vacation."),
  },
  { name: "is_paid", label: t("Paid leave"), type: "switch" },
  { name: "enabled", label: t("Enabled"), type: "switch" },
  {
    name: "annual_allowance_hours",
    label: t("Annual allowance (hours)"),
    type: "hours",
    help: t("The hours a person has each year. Leave empty for none."),
  },
  {
    name: "accrual_hours_per_month",
    label: t("Accrual hours per month"),
    type: "hours",
    help: t("The leave builds up each month. With an annual allowance too, the allowance is the cap."),
  },
  {
    name: "carryover_max_hours",
    label: t("Maximum carry-over (hours)"),
    type: "hours",
    help: t("How many unused hours from last year stay. Leave empty for no carry-over."),
  },
  {
    name: "carryover_expiry",
    label: t("Carry-over end date"),
    type: "text",
    maxLength: 5,
    placeholder: t("03-31"),
    help: t("The last day the carried-over hours can be used, as MM-DD. Leave empty for the whole year."),
  },
];

export default function LeaveTypeForm() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const editing = id !== undefined;
  // The leave type comes from the list, since there is no door for one leave type.
  const list = useQuery({
    queryKey: ["time_off", "leave-types", "all"],
    queryFn: () => api.get<{ leave_types: LeaveType[] }>(`${timeOffApi}/leave-types`, { enabled_only: false }),
  });
  const current = editing ? list.data?.leave_types.find((lt) => String(lt.id) === id) : undefined;
  const head = (
    <PageHead
      title={editing ? t("Edit leave type") : t("New leave type")}
      back={{ to: "/time-off/leave-types", label: t("Leave types") }}
    />
  );
  if (editing && !list.data) {
    return (
      <>
        {head}
        {list.error ? <ErrorBox error={list.error} retry={() => void list.refetch()} /> : <Loading />}
      </>
    );
  }
  if (editing && !current) {
    return (
      <>
        {head}
        <ErrorBox error={new Error(t("This leave type was not found."))} />
      </>
    );
  }

  const save = async (values: Values) => {
    if (editing) {
      await api.put(`${timeOffApi}/leave-types/${id}`, values);
      toast(t("Leave type updated."));
    } else {
      await api.post(`${timeOffApi}/leave-types`, values);
      toast(t("Leave type created."));
    }
    await client.invalidateQueries({ queryKey: ["time_off"] });
    await navigate("/time-off/leave-types");
  };

  return (
    <>
      {head}
      <Card>
        <Form
          fields={fields()}
          values={current ? { ...current } : { is_paid: true, enabled: true }}
          submitLabel={editing ? t("Save changes") : t("Create leave type")}
          onCancel={() => void navigate("/time-off/leave-types")}
          onSubmit={save}
        />
      </Card>
    </>
  );
}
