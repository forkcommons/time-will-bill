import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Button, Card, Form, t, useToast, type Values } from "../../kit";
import {
  rowsFromTemplate, rowsFromValues, templateBaseValues, templateBody, templateFields, valuesWithRows, type TaskRow,
} from "./fields.ts";
import { templatesApi } from "./parts.tsx";
import type { Template } from "./types/index.ts";

export default function TemplateForm({ template }: { template?: Template }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [rows, setRows] = useState<TaskRow[]>(() => rowsFromTemplate(template));
  const [latest, setLatest] = useState<Values>(() => templateBaseValues(template));
  const count = rows.length;

  const addTask = () => {
    const current = rowsFromValues(latest, count);
    setRows([...current, { name: "", priority: "medium", hours: "" }]);
  };
  const removeTask = () => {
    const current = rowsFromValues(latest, count);
    const next = current.slice(0, -1);
    setRows(next.length ? next : [{ name: "", priority: "medium", hours: "" }]);
  };

  const save = async (values: Values) => {
    const body = templateBody(values, count);
    if (template) {
      await api.put(`${templatesApi}/${template.id}`, body);
      toast(t("Template updated successfully."));
      await client.invalidateQueries({ queryKey: ["projecttemplates"] });
      await navigate(`/project-templates/${template.id}`);
    } else {
      const reply = await api.post<{ template: Template }>(templatesApi, body);
      toast(t("Template created successfully."));
      await client.invalidateQueries({ queryKey: ["projecttemplates"] });
      await navigate(`/project-templates/${reply.template.id}`);
    }
  };

  return (
    <Card
      title={t("Project Template")}
      actions={
        <>
          <Button small onClick={addTask}>{t("Add Task")}</Button>
          <Button small onClick={removeTask} disabled={count <= 1}>{t("Remove Task")}</Button>
        </>
      }
    >
      <Form
        key={count}
        fields={templateFields(count)}
        values={valuesWithRows(latest, rows)}
        onChange={(next) => setLatest(next)}
        submitLabel={template ? t("Update Template") : t("Create Template")}
        cancelLabel={t("Cancel")}
        onCancel={() => void navigate(template ? `/project-templates/${template.id}` : "/project-templates")}
        onSubmit={save}
      />
    </Card>
  );
}
