import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, ApiError, Card, Form, Grid, LinkButton, PageHead, t, useToast, type Values } from "../../kit";
import { checkTarget, commonFields, targetField } from "./fields.ts";
import { goalsApi } from "./parts.tsx";
import type { Goal } from "./types/index.ts";

export default function GoalCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  /** The goal that already exists for the chosen week. */
  const [existing, setExisting] = useState<number | null>(null);
  const create = async (values: Values) => {
    const problem = checkTarget(values.target_hours);
    if (problem) throw new ApiError(422, problem, "", { target_hours: problem });
    setExisting(null);
    try {
      await api.post<{ weekly_goal: Goal }>(goalsApi, values);
    } catch (e) {
      if (e instanceof ApiError && e.code === "goal_exists") setExisting((e.data as { goal_id: number }).goal_id);
      throw e;
    }
    await client.invalidateQueries({ queryKey: ["goals"] });
    toast(t("Weekly time goal created successfully!"));
    await navigate("/goals");
  };
  return (
    <>
      <PageHead title={t("Create Weekly Time Goal")} sub={t("Set a target for hours to work this week")} back={{ to: "/goals", label: t("Weekly Goals") }} />
      <Grid min={20}>
        <Card>
          {existing !== null && (
            <p><LinkButton to={`/goals/${existing}/edit`} small>{t("Edit Goal")}</LinkButton></p>
          )}
          <Form
            fields={[
              targetField(),
              { name: "week_start_date", label: t("Week Start Date"), type: "date", help: t("Leave blank to use current week (starting Monday)") },
              ...commonFields(),
            ]}
            submitLabel={t("Create Goal")}
            onCancel={() => void navigate("/goals")}
            onSubmit={create}
          />
        </Card>
        <Card title={t("Tips for Setting Goals")}>
          <ul>
            <li>{t("Be realistic: Consider holidays, meetings, and other commitments")}</li>
            <li>{t("Start conservative: You can always adjust your goal later")}</li>
            <li>{t("Track progress: Check your dashboard regularly to stay on track")}</li>
            <li>{t("Typical full-time: 40 hours per week (8 hours/day, 5 days)")}</li>
            <li>{t('Use "Exclude weekends" for a 5-day work week (Monday-Friday) instead of 7 days')}</li>
          </ul>
        </Card>
      </Grid>
    </>
  );
}
