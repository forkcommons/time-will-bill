import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Card,
  ConfirmDelete,
  EmptyState,
  ErrorBox,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import { TEMPLATES_API } from "./parts.tsx";
import type { Template } from "./types/index.ts";

export default function BoardTemplates() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<Template | null>(null);
  const query = useQuery({
    queryKey: ["kanban", "templates"],
    queryFn: () => api.get<{ templates: Template[] }>(TEMPLATES_API),
  });
  if (!query.data) {
    return query.error ? (
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
    ) : (
      <Loading />
    );
  }
  const templates = query.data.templates;
  const remove = async () => {
    if (!deleting) return;
    const reply = await api.del<{ message: string }>(`${TEMPLATES_API}/${deleting.id}`);
    await client.invalidateQueries({ queryKey: ["kanban"] });
    toast(reply.message);
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Kanban Board Templates")}
        sub={t("Reusable column layouts you can apply to any board")}
        actions={
          <LinkButton to="/kanban/columns">{t("Manage Columns")}</LinkButton>
        }
      />
      <Card>
        {templates.length === 0 ? (
          <EmptyState
            title={t("No board templates yet")}
            text={t("Save a column layout from the Manage Columns page to create one.")}
          >
            <LinkButton to="/kanban/columns" variant="primary">
              {t("Manage Columns")}
            </LinkButton>
          </EmptyState>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Name")}</th>
                  <th scope="col">{t("Description")}</th>
                  <th scope="col" className="end">{t("Columns")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {templates.map((template) => (
                  <tr key={template.id}>
                    <td data-label={t("Name")}>
                      <strong>{template.name}</strong>
                    </td>
                    <td data-label={t("Description")} data-raw="">
                      {template.description ?? "—"}
                    </td>
                    <td data-label={t("Columns")} className="end" data-fmt="">
                      {template.column_count}
                    </td>
                    <td data-label={t("Actions")}>
                      <Button small variant="danger" onClick={() => setDeleting(template)}>
                        {t("Delete")}
                      </Button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Board Template")}
        lost={t(
          'The template "{name}" will be deleted. Existing boards are not affected; only the saved layout is removed.',
          { name: deleting?.name ?? "" },
        )}
        label={t("Delete Template")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
