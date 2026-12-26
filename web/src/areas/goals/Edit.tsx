import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, ApiError, Button, Card, ConfirmDelete, DateText, ErrorBox, Facts, Form, Hours, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { checkTarget, commonFields, targetField } from "./fields.ts";
import { goalsApi, statuses } from "./parts.tsx";
import { useGoal } from "./useGoal.ts";

export default function GoalEdit() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useGoal();
  const [asking, setAsking] = useState(false);
  const goal = query.data?.weekly_goal;
  if (!goal) return query.error ? <ErrorBox error={query.error} /> : <Loading />;

  const save = async (values: Values) => {
    const problem = checkTarget(values.target_hours);
    if (problem) throw new ApiError(422, problem, "", { target_hours: problem });
    await api.put(`${goalsApi}/${goal.id}`, values);
    await client.invalidateQueries({ queryKey: ["goals"] });
    toast(t("Weekly time goal updated successfully!"));
    await navigate(`/goals/${goal.id}`);
  };
  const remove = async () => {
    await api.del(`${goalsApi}/${goal.id}`);
    toast(t("Weekly time goal deleted successfully"));
    await navigate("/goals");
    // Every list and sum is old now; the deleted goal itself must not be asked for again.
    await client.invalidateQueries({ queryKey: ["goals"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(goal.id)) });
  };
  return (
    <>
      <PageHead title={t("Edit Weekly Time Goal")} back={{ to: `/goals/${goal.id}`, label: t("Weekly Goal Details") }} actions={<Button variant="danger" onClick={() => setAsking(true)}>{t("Delete Goal")}</Button>} />
      <Card>
        <Stack>
          <Facts items={[
            [t("Week Period"), <><DateText value={goal.week_start_date} /> – <DateText value={goal.week_end_date} /></>],
            [t("Current Progress"), <><Hours hours={goal.actual_hours} /> / <Hours hours={goal.target_hours} /></>],
          ]} />
          <Form
            fields={[targetField(), ...commonFields().slice(0, 1), { name: "status", label: t("Status"), type: "choice", required: true, options: statuses() }, ...commonFields().slice(1)]}
            values={{ ...goal }}
            submitLabel={t("Save Changes")}
            onCancel={() => void navigate(`/goals/${goal.id}`)}
            onSubmit={save}
          />
        </Stack>
      </Card>
      <ConfirmDelete open={asking} title={t("Delete Goal")} lost={t("Are you sure you want to delete this goal?") + " " + t("The target and its notes are lost. Your time entries stay.")} onClose={() => setAsking(false)} onDelete={remove} />
    </>
  );
}
