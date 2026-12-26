import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Button, Card, ErrorBox, Form, Grid, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { LATE_FEE_TYPES, POLICIES } from "./parts.tsx";
import type { Policy } from "./types/index.ts";

interface LevelDraft {
  days_offset: string;
  template_name: string;
  late_fee_type: string;
  late_fee_value: string;
  sort_order: string;
  active: boolean;
}

function toDraft(levels: Policy["levels"]): LevelDraft[] {
  return levels.map((level) => ({
    days_offset: String(level.days_offset),
    template_name: level.template_name ?? "",
    late_fee_type: level.late_fee_type ?? "",
    late_fee_value: level.late_fee_value === null ? "" : String(level.late_fee_value),
    sort_order: String(level.sort_order),
    active: level.active,
  }));
}

function PolicyEditor({ policy }: { policy?: Policy }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [levels, setLevels] = useState<LevelDraft[]>(() => (policy ? toDraft(policy.levels) : []));
  const change = (index: number, patch: Partial<LevelDraft>) =>
    setLevels((old) => old.map((row, i) => (i === index ? { ...row, ...patch } : row)));
  const save = async (values: Values) => {
    const body = {
      ...values,
      levels: levels.map((row) => ({
        days_offset: row.days_offset === "" ? null : Number(row.days_offset),
        template_name: row.template_name.trim() || null,
        late_fee_type: row.late_fee_type || null,
        late_fee_value: row.late_fee_value.trim() === "" ? null : row.late_fee_value,
        sort_order: row.sort_order === "" ? 0 : Number(row.sort_order),
        active: row.active,
      })),
    };
    if (policy) {
      await api.put(`${POLICIES}/${policy.id}`, body);
      toast(t("Reminder policy updated"));
    } else {
      await api.post(POLICIES, body);
      toast(t("Reminder policy created"));
    }
    await client.invalidateQueries({ queryKey: ["reminder-policies"] });
    await navigate("/admin/reminder-policies");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={policy ? t("Edit Reminder Policy") : t("New Reminder Policy")}
        sub={policy ? policy.name : t("A name and the days on which a bill gets a reminder")}
        back={{ to: "/admin/reminder-policies", label: t("Reminder Policies") }}
      />
      <Card>
        <Form
          fields={[
            { name: "name", label: t("Policy Name"), type: "text", required: true, maxLength: 100 },
            { name: "active", label: t("Active"), type: "switch" },
            { name: "is_default", label: t("System Default"), type: "switch", help: t("The default policy is used for a bill whose client has no policy of its own.") },
          ]}
          values={
            policy
              ? { name: policy.name, active: policy.active, is_default: policy.is_default }
              : { name: "", active: true, is_default: false }
          }
          submitLabel={t("Save Policy")}
          onCancel={() => void navigate("/admin/reminder-policies")}
          onSubmit={save}
        >
          <Stack>
            <h2>{t("Levels")}</h2>
            <p className="help">{t("Days offset: negative = before due date, positive = after due date.")}</p>
            {levels.length === 0 && <p className="muted">{t("No levels yet. Add a level below.")}</p>}
            {levels.map((row, index) => {
              const base = `level-${index}`;
              return (
                <div key={index} className="card">
                  <Grid min={12}>
                    <div className="field">
                      <label htmlFor={`${base}-offset`}>{t("Days offset")}</label>
                      <input id={`${base}-offset`} type="number" className="num-input" value={row.days_offset} onChange={(e) => change(index, { days_offset: e.target.value })} />
                    </div>
                    <div className="field">
                      <label htmlFor={`${base}-template`}>{t("Template name")}</label>
                      <input id={`${base}-template`} type="text" value={row.template_name} onChange={(e) => change(index, { template_name: e.target.value })} />
                    </div>
                    <div className="field">
                      <label htmlFor={`${base}-fee-type`}>{t("Late fee type")}</label>
                      <select id={`${base}-fee-type`} value={row.late_fee_type} onChange={(e) => change(index, { late_fee_type: e.target.value })}>
                        {LATE_FEE_TYPES.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
                      </select>
                    </div>
                    <div className="field">
                      <label htmlFor={`${base}-fee-value`}>{t("Late fee value")}</label>
                      <input id={`${base}-fee-value`} type="number" step="0.01" className="num-input" value={row.late_fee_value} onChange={(e) => change(index, { late_fee_value: e.target.value })} />
                    </div>
                    <div className="field">
                      <label htmlFor={`${base}-sort`}>{t("Sort order")}</label>
                      <input id={`${base}-sort`} type="number" className="num-input" value={row.sort_order} onChange={(e) => change(index, { sort_order: e.target.value })} />
                    </div>
                    <div className="field">
                      <label className="check">
                        <input type="checkbox" checked={row.active} onChange={(e) => change(index, { active: e.target.checked })} />
                        <span>{t("Active")}</span>
                      </label>
                    </div>
                  </Grid>
                  <div className="row end">
                    <Button small variant="danger" onClick={() => setLevels((old) => old.filter((_, i) => i !== index))}>{t("Remove")}</Button>
                  </div>
                </div>
              );
            })}
            <div>
              <Button
                onClick={() =>
                  setLevels((old) => [
                    ...old,
                    { days_offset: "", template_name: "", late_fee_type: "", late_fee_value: "", sort_order: String(old.length), active: true },
                  ])
                }
              >
                {t("Add Level")}
              </Button>
            </div>
          </Stack>
        </Form>
      </Card>
    </Stack>
  );
}

export default function ReminderPolicyForm() {
  const { id } = useParams();
  const query = useQuery({
    queryKey: ["reminder-policies", "one", id],
    queryFn: () => api.get<{ policy: Policy }>(`${POLICIES}/${id}`),
    enabled: Boolean(id),
  });
  if (!id) return <PolicyEditor />;
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  return <PolicyEditor policy={query.data.policy} />;
}
