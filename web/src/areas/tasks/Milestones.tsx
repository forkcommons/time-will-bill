import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Progress,
  Row,
  Stack,
  t,
  useLive,
  useToast,
} from "../../kit";
import { milestoneTone } from "./parts.tsx";
import type { Milestone, MilestoneList } from "./types/index.ts";

export default function Milestones() {
  const { projectId } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["milestones", projectId],
    queryFn: () => api.get<MilestoneList>(`/api/v1/projects/${projectId}/milestones`),
    enabled: Boolean(projectId),
  });
  useLive("task.", () => void query.refetch());
  const [asking, setAsking] = useState<Milestone | null>(null);
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const { project, milestones, can_edit } = query.data;

  const remove = async () => {
    if (!asking) return;
    await api.del(`/api/v1/milestones/${asking.id}`);
    toast(t("Milestone deleted"));
    await client.invalidateQueries({ queryKey: ["milestones"] });
    await client.invalidateQueries({ queryKey: ["tasks"] });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Milestones")}
        sub={<><Data>{project.name}</Data>{project.client_name && <> · <Data>{project.client_name}</Data></>}</>}
        back={{ to: `/tasks?project_id=${project.id}`, label: t("Tasks") }}
        actions={can_edit && <LinkButton to={`/projects/${project.id}/milestones/new`} variant="primary">{t("New Milestone")}</LinkButton>}
      />
      {milestones.length === 0 && (
        <EmptyState title={t("No Milestones Yet")} text={t("Break the project into milestones to track progress and due dates.")}>
          {can_edit && <LinkButton to={`/projects/${project.id}/milestones/new`} variant="primary">{t("New Milestone")}</LinkButton>}
        </EmptyState>
      )}
      {milestones.length > 0 && (
        <Grid min={22}>
          {milestones.map((m) => (
            <Card key={m.id}>
              <Stack gap="small">
                <Row between>
                  <h2 data-raw="">{m.name}</h2>
                  <Row>
                    <LinkButton to={`/tasks?project_id=${project.id}&milestone_id=${m.id}`} small>{t("Tasks")}</LinkButton>
                    {can_edit && <LinkButton to={`/milestones/${m.id}/edit`} small>{t("Edit")}</LinkButton>}
                    {can_edit && <Button small variant="danger" onClick={() => setAsking(m)}>{t("Delete")}</Button>}
                  </Row>
                </Row>
                {m.description && <p data-raw="">{m.description}</p>}
                <Row>
                  <Badge tone={milestoneTone[m.status]}><Data>{m.status_display}</Data></Badge>
                  {m.is_overdue && <Badge tone="bad">{t("Overdue")}</Badge>}
                  <span>
                    {m.due_date ? <>{t("Due")}: <DateText value={m.due_date} /></> : <span className="muted">{t("No due date")}</span>}
                  </span>
                </Row>
                <Row between>
                  <span>{t("{done} / {total} tasks", { done: m.completed_task_count, total: m.task_count })}</span>
                  <strong data-fmt="">{m.progress_percentage}%</strong>
                </Row>
                <Progress value={m.progress_percentage} label={t("Progress")} />
              </Stack>
            </Card>
          ))}
        </Grid>
      )}
      <ConfirmDelete
        open={asking !== null}
        title={t("Delete Milestone")}
        lost={t("Delete this milestone? Tasks keep their place; only the link to the milestone is lost.")}
        onClose={() => setAsking(null)}
        onDelete={remove}
      />
      <p><LinkButton to={`/tasks?project_id=${project.id}`} small>{t("View tasks of this project")}</LinkButton></p>
    </Stack>
  );
}
