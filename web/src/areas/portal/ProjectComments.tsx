import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Card, Data, DateText, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { PortalNav, portalApi } from "./parts.tsx";
import type { ProjectCommentsReply } from "./types/index.ts";

export default function PortalProjectComments() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["portal", "projects", id, "comments"],
    queryFn: () => api.get<ProjectCommentsReply>(`${portalApi}/projects/${encodeURIComponent(id)}/comments`),
  });
  const post = async (values: Values) => {
    await api.post(`${portalApi}/projects/${encodeURIComponent(id)}/comments`, { comment: values.comment });
    await client.invalidateQueries({ queryKey: ["portal", "projects", id, "comments"] });
    toast(t("Comment added successfully."));
  };
  if (query.isError) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) {
    return (
      <Stack gap="large">
        <PortalNav />
        <PageHead title={t("Project Comments")} back={{ to: "/client-portal/projects", label: t("Projects") }} />
        <Loading />
      </Stack>
    );
  }
  const { project, comments } = query.data;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Project Comments")}
        sub={<Data>{project.name}</Data>}
        back={{ to: "/client-portal/projects", label: t("Projects") }}
      />
      <Card title={t("Add Comment")}>
        <Form
          fields={[{ name: "comment", label: t("Your Comment"), type: "textarea", required: true, placeholder: t("Enter your comment...") }]}
          submitLabel={t("Post Comment")}
          onSubmit={post}
        />
      </Card>
      <Card title={t("Comments")}>
        {comments.length === 0 ? (
          <div>
            <h3>{t("No Comments")}</h3>
            <p className="muted">{t("Be the first to comment on this project.")}</p>
          </div>
        ) : (
          <Stack gap="small">
            {comments.map((comment) => (
              <div key={comment.id}>
                <strong data-raw="">{comment.author_name ?? t("Unknown")}</strong>
                {comment.is_client_comment && <span className="muted"> · {t("Client")}</span>}
                {" · "}
                <DateText value={comment.created_at} />
                <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{comment.content}</p>
              </div>
            ))}
          </Stack>
        )}
      </Card>
    </Stack>
  );
}
