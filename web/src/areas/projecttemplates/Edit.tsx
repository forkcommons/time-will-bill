import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Button, ConfirmDelete, ErrorBox, Loading, PageHead, Stack, t, useMe, useToast } from "../../kit";
import { templatesApi, useTemplate } from "./parts.tsx";
import TemplateForm from "./TemplateForm.tsx";

export default function TemplateEdit() {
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
  if (template.created_by !== me.user.id) {
    return <ErrorBox error={t("You do not have permission to edit this template.")} />;
  }
  const remove = async () => {
    await api.del(`${templatesApi}/${template.id}`);
    toast(t("Template deleted successfully."));
    await navigate("/project-templates");
    await client.invalidateQueries({ queryKey: ["projecttemplates"] });
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Project Template")}
        sub={<span data-raw="">{template.name}</span>}
        back={{ to: `/project-templates/${template.id}`, label: t("Project Template") }}
        actions={<Button variant="danger" onClick={() => setAsking(true)}>{t("Delete Template")}</Button>}
      />
      <TemplateForm template={template} />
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
