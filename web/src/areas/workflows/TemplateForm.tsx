import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  ApiError,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { triggerTypes, V1 } from "./parts.tsx";
import { RuleBody, ruleProblems } from "./RuleEditor.tsx";
import type { Template } from "./types/index.ts";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";

const EXAMPLE_ACTIONS: JsonValue[] = [
  { type: "send_notification", title: "Workflow triggered", message: "A rule was triggered." },
];

function TemplateEditor({ template }: { template: Template | undefined }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const editing = template !== undefined;
  const [trigger, setTrigger] = useState(template?.trigger_type ?? "task_status_change");
  const [conditions, setConditions] = useState<JsonValue[]>(() => {
    const raw = template?.trigger_conditions;
    if (Array.isArray(raw)) return raw;
    if (raw === null || raw === undefined || raw === false || raw === "") return [];
    return [raw];
  });
  const [actions, setActions] = useState<JsonValue[]>(() => {
    const raw = template?.actions;
    const list = Array.isArray(raw) ? raw : raw === null || raw === undefined || raw === false || raw === "" ? [] : [raw];
    return list.length ? list : EXAMPLE_ACTIONS;
  });
  const [ruleError, setRuleError] = useState("");
  const fields: Field[] = [
    { name: "category", label: t("Category"), type: "text", placeholder: t("For example, Notifications") },
    { name: "tags", label: t("Tags"), type: "text", placeholder: t("comma, separated"), help: t("Comma separated") },
    { name: "is_public", label: t("Public template (visible to all users)"), type: "switch" },
    { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Optional description") },
    {
      name: "trigger_type",
      label: t("Trigger"),
      type: "choice",
      required: true,
      options: triggerTypes(),
      tip: t("Choose what starts this step."),
    },
  ];
  const tags = Array.isArray(template?.tags) ? template.tags.map((tag) => String(tag)).join(", ") : "";
  const values: Values = template
    ? {
        category: template.category ?? "",
        tags,
        is_public: template.is_public,
        name: template.name,
        description: template.description ?? "",
        trigger_type: template.trigger_type,
      }
    : { category: "", tags: "", is_public: true, name: "", description: "", trigger_type: "task_status_change" };
  const save = async (input: Values) => {
    setRuleError("");
    const problems = ruleProblems(String(input.trigger_type ?? trigger), conditions, actions);
    if (problems.length) {
      setRuleError(problems.join(" "));
      throw new ApiError(422, problems.join(" "));
    }
    const description = String(input.description ?? "").trim();
    const category = String(input.category ?? "").trim();
    const payload = {
      category: category === "" ? null : category,
      tags: String(input.tags ?? "").split(",").map((tag) => tag.trim()).filter(Boolean),
      is_public: Boolean(input.is_public),
      name: input.name,
      description: description === "" ? null : description,
      trigger_type: input.trigger_type,
      trigger_conditions: conditions,
      actions,
    };
    if (editing && template) {
      await api.put(`${V1}/templates/${template.id}`, payload);
      await client.invalidateQueries({ queryKey: ["workflows", "templates"] });
      toast(t("Workflow template updated"));
    } else {
      await api.post(`${V1}/templates`, payload);
      await client.invalidateQueries({ queryKey: ["workflows", "templates"] });
      toast(t("Workflow template created"));
    }
    await navigate("/workflows/templates");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Workflow Template") : t("New Workflow Template")}
        back={{ to: "/workflows/templates", label: t("Workflow Templates") }}
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={editing ? t("Save Template") : t("Create Template")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/workflows/templates")}
          onChange={(next) => setTrigger(String(next.trigger_type ?? ""))}
          onSubmit={save}
        >
          <div className="stack">
            <h3>{t("Conditions and actions")}</h3>
            <p className="help">
              {t("Add conditions and actions with the lists and fields. The sentence says in plain words what the step will do.")}
            </p>
            {ruleError && (
              <p className="error-text" role="alert">
                {ruleError}
              </p>
            )}
            <RuleBody
              trigger={trigger}
              conditions={conditions}
              actions={actions}
              onConditions={setConditions}
              onActions={setActions}
            />
          </div>
        </Form>
      </Card>
    </Stack>
  );
}

export default function WorkflowTemplateForm() {
  const { id } = useParams();
  const editing = id !== undefined;
  const query = useQuery({
    queryKey: ["workflows", "template", id],
    enabled: editing,
    queryFn: () => api.get<{ template: Template }>(`${V1}/templates/${encodeURIComponent(id ?? "")}`),
  });
  if (editing) {
    if (!query.data?.template) {
      return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
    }
    return <TemplateEditor key={query.data.template.id} template={query.data.template} />;
  }
  return <TemplateEditor key="new" template={undefined} />;
}
