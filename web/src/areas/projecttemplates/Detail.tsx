import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api, Badge, Button, Card, ConfirmDelete, Data, DateText, EmptyState, ErrorBox, Facts, Hours, LinkButton, Loading,
  Money, Num, PageHead, Stack, t, useMe, useToast,
} from "../../kit";
import { billingLabel, TagList, taskPriority, templatesApi, useTemplate } from "./parts.tsx";

export default function TemplateDetail() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const me = useMe();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const query = useTemplate();
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return <ErrorBox error={t("This was not found. It may have been deleted, or you may not see it.")} />;
  const template = query.data.project_template;
  const mine = template.created_by === me.user.id;
  const c = template.config;
  const remove = async () => {
    await api.del(`${templatesApi}/${template.id}`);
    toast(t("Template deleted successfully."));
    await navigate("/project-templates");
    await client.invalidateQueries({ queryKey: ["projecttemplates"] });
  };
  return (
    <Stack gap="large">
      <PageHead
        title={template.name}
        raw
        back={{ to: "/project-templates", label: t("Project Templates") }}
        sub={
          <span className="row">
            {template.category && <span data-raw="">{template.category}</span>}
            <Badge tone={template.is_public ? "good" : "neutral"}>{template.is_public ? t("Public") : t("Private")}</Badge>
          </span>
        }
        actions={
          <>
            {mine && <LinkButton to={`/project-templates/${template.id}/edit`} small>{t("Edit Template")}</LinkButton>}
            <LinkButton to={`/project-templates/${template.id}/create-project`} variant="primary" small>{t("Create Project")}</LinkButton>
          </>
        }
      />
      {template.description && (
        <Card title={t("Description")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{template.description}</p>
        </Card>
      )}
      {template.tags.length > 0 && (
        <Card title={t("Tags")}>
          <TagList tags={template.tags} />
        </Card>
      )}
      <Card title={t("Project Configuration")}>
        <Facts
          items={[
            [t("How do you bill this project?"), <Data>{billingLabel(c.billing_type ?? (c.billable === false ? "nonbillable" : "hourly"))}</Data>],
            [t("Hourly Rate"), <Money value={c.hourly_rate} />],
            [t("Estimated Hours"), c.estimated_hours === null ? "—" : <Hours hours={c.estimated_hours} />],
            [t("Budget Amount"), <Money value={c.budget_amount} />],
            [t("Alert Threshold (%)"), <Num value={c.budget_threshold_percent ?? 80} />],
            [t("Billing Reference"), c.billing_ref ? <Data>{c.billing_ref}</Data> : "—"],
            [t("Project Code"), c.code ? <Data>{c.code}</Data> : "—"],
          ]}
        />
      </Card>
      <Card title={t("Template Tasks ({count})", { count: template.tasks.length })}>
        {!template.tasks.length ? (
          <EmptyState title={t("No tasks in this template")} text={t("Tasks are created when a project is made from this template.")} />
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Task Name")}</th>
                <th scope="col">{t("Priority")}</th>
                <th scope="col" className="end">{t("Estimated Hours")}</th>
              </tr>
            </thead>
            <tbody>
              {template.tasks.map((task, index) => (
                <tr key={`${index}-${task.name}`}>
                  <td data-label={t("Task Name")} data-raw="">{task.name}</td>
                  <td data-label={t("Priority")}>{taskPriority(task.priority)}</td>
                  <td data-label={t("Estimated Hours")} className="end">{task.estimated_hours === null ? "—" : <Hours hours={task.estimated_hours} />}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("Template Info")}>
        <Facts
          items={[
            [t("Uses"), <Num value={template.usage_count} />],
            [t("Last Used"), <DateText value={template.last_used_at} />],
            [t("Created"), <DateText value={template.created_at} />],
            [t("Updated"), <DateText value={template.updated_at} />],
          ]}
        />
        {mine && (
          <p><Button variant="danger" onClick={() => setAsking(true)}>{t("Delete Template")}</Button></p>
        )}
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Template")}
        label={t("Delete Template")}
        lost={t("This template is removed. Projects already made from it stay.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
