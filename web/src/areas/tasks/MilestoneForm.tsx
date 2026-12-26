import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  ApiError,
  Card,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { milestoneValues } from "./fields.ts";
import { milestoneStatuses } from "./parts.tsx";
import type { Milestone, MilestoneDetail } from "./types/index.ts";

const fields = (): Field[] => [
  { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
  { name: "description", label: t("Description"), type: "textarea" },
  { name: "due_date", label: t("Due Date"), type: "date" },
  { name: "status", label: t("Status"), type: "choice", required: true, options: milestoneStatuses() },
];

export default function MilestoneForm() {
  const { projectId: routeProject, id } = useParams();
  const editing = id !== undefined;
  const detail = useQuery({
    queryKey: ["milestones", "one", id],
    queryFn: () => api.get<MilestoneDetail>(`/api/v1/milestones/${id}`),
    enabled: editing,
  });
  if (editing && detail.isPending) return <Loading />;
  if (editing && detail.error) return <ErrorBox error={detail.error} retry={() => void detail.refetch()} />;
  if (editing && detail.data && !detail.data.can_edit) {
    return <ErrorBox error={new ApiError(403, t("You do not have permission to edit milestones"))} />;
  }
  const projectId = editing && detail.data ? detail.data.project.id : Number(routeProject);
  const projectName = editing && detail.data ? detail.data.project.name : undefined;
  const milestone = editing && detail.data ? detail.data.milestone : undefined;
  return <MilestoneFormInner projectId={projectId} projectName={projectName} milestone={milestone} />;
}

function MilestoneFormInner({ projectId, projectName, milestone }: {
  projectId: number;
  projectName: string | undefined;
  milestone: Milestone | undefined;
}) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const initial: Values = milestone ? milestoneValues(milestone) : { status: "upcoming" };

  const save = async (values: Values) => {
    const body = {
      name: values.name,
      description: values.description || null,
      due_date: values.due_date || null,
      status: values.status,
    };
    if (milestone) {
      await api.put(`/api/v1/milestones/${milestone.id}`, body);
    } else {
      await api.post(`/api/v1/projects/${projectId}/milestones`, body);
    }
    await client.invalidateQueries({ queryKey: ["milestones"] });
    await client.invalidateQueries({ queryKey: ["tasks"] });
    toast(milestone ? t("Milestone updated") : t("Milestone created"));
    await navigate(`/projects/${projectId}/milestones`);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={milestone ? t("Edit Milestone") : t("New Milestone")}
        sub={projectName}
        back={{ to: `/projects/${projectId}/milestones`, label: t("Milestones") }}
        actions={<LinkButton to={`/projects/${projectId}/milestones`}>{t("Cancel")}</LinkButton>}
      />
      <Card>
        <Form
          fields={fields()}
          values={initial}
          submitLabel={t("Save")}
          onCancel={() => void navigate(`/projects/${projectId}/milestones`)}
          onSubmit={save}
        />
      </Card>
    </Stack>
  );
}
