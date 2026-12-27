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
import { triggerTypes, WORKFLOWS } from "./parts.tsx";
import { RuleBody, ruleProblems } from "./RuleEditor.tsx";
import type { Rule } from "./types/index.ts";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";

const EXAMPLE_ACTIONS: JsonValue[] = [
  { type: "send_notification", title: "Workflow triggered", message: "A workflow rule was triggered." },
];

function WorkflowEditor({ rule }: { rule: Rule | undefined }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const editing = rule !== undefined;
  const [trigger, setTrigger] = useState(rule?.trigger_type ?? "task_status_change");
  const [conditions, setConditions] = useState<JsonValue[]>(() => {
    const raw = rule?.trigger_conditions;
    if (Array.isArray(raw)) return raw;
    if (raw === null || raw === undefined || raw === false || raw === "") return [];
    return [raw];
  });
  const [actions, setActions] = useState<JsonValue[]>(() => {
    const raw = rule?.actions;
    const list = Array.isArray(raw) ? raw : raw === null || raw === undefined || raw === false || raw === "" ? [] : [raw];
    return list.length ? list : EXAMPLE_ACTIONS;
  });
  const [ruleError, setRuleError] = useState("");

  const fields: Field[] = [
    {
      name: "name",
      label: t("Name"),
      type: "text",
      required: true,
      maxLength: 200,
      placeholder: t("For example, Notify on task completion"),
    },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Optional description") },
    {
      name: "trigger_type",
      label: t("Trigger"),
      type: "choice",
      required: true,
      options: triggerTypes(),
      tip: t("Choose what starts this step."),
    },
    {
      name: "priority",
      label: t("Priority"),
      type: "number",
      help: t("Higher priority rules run first"),
    },
    { name: "enabled", label: t("Enabled"), type: "switch" },
  ];

  const values: Values = rule
    ? {
        name: rule.name,
        description: rule.description ?? "",
        trigger_type: rule.trigger_type,
        priority: String(rule.priority),
        enabled: rule.enabled,
      }
    : {
        name: "",
        description: "",
        trigger_type: "task_status_change",
        priority: "0",
        enabled: true,
      };

  const save = async (input: Values) => {
    setRuleError("");
    const problems = ruleProblems(String(input.trigger_type ?? trigger), conditions, actions);
    if (problems.length) {
      setRuleError(problems.join(" "));
      throw new ApiError(422, problems.join(" "));
    }
    const description = String(input.description ?? "").trim();
    const payload = {
      name: input.name,
      description: description === "" ? null : description,
      trigger_type: input.trigger_type,
      trigger_conditions: conditions,
      actions,
      enabled: Boolean(input.enabled),
      priority: Number(input.priority) || 0,
    };
    if (editing && rule) {
      await api.put(`${WORKFLOWS}/${rule.id}`, payload);
      await client.invalidateQueries({ queryKey: ["workflows"] });
      toast(t("Workflow updated successfully"));
      await navigate(`/workflows/${rule.id}`);
    } else {
      const reply = await api.post<{ workflow: Rule }>(WORKFLOWS, payload);
      await client.invalidateQueries({ queryKey: ["workflows"] });
      toast(t("Workflow created successfully"));
      await navigate(`/workflows/${reply.workflow.id}`);
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Workflow") : t("Create Workflow")}
        back={
          editing && rule
            ? { to: `/workflows/${rule.id}`, label: t("Workflow Details") }
            : { to: "/workflows", label: t("Workflows") }
        }
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={editing ? t("Save") : t("Create Workflow")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(editing && rule ? `/workflows/${rule.id}` : "/workflows")}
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

export default function WorkflowForm() {
  const { id } = useParams();
  const editing = id !== undefined;
  const query = useQuery({
    queryKey: ["workflows", "one", id],
    enabled: editing,
    queryFn: () => api.get<{ workflow: Rule }>(`${WORKFLOWS}/${encodeURIComponent(id ?? "")}`),
  });
  if (editing) {
    if (!query.data?.workflow) {
      return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
    }
    return <WorkflowEditor key={query.data.workflow.id} rule={query.data.workflow} />;
  }
  return <WorkflowEditor key="new" rule={undefined} />;
}
