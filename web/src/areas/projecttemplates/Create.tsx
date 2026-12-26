import { PageHead, Stack, t } from "../../kit";
import TemplateForm from "./TemplateForm.tsx";

export default function TemplateCreate() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Create Project Template")}
        sub={t("Create a reusable template for quick project setup")}
        back={{ to: "/project-templates", label: t("Project Templates") }}
      />
      <TemplateForm />
    </Stack>
  );
}
