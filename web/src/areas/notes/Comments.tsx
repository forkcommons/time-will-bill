import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  ApiError,
  Avatar,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  toFormData,
  useLive,
  useMe,
  useToast,
  type Values,
} from "../../kit";
import { commentsApi, targetOf, targetTypeLabel, targetTypes } from "./parts.tsx";
import type { Comment, CommentAttachment } from "./types/index.ts";

const MAX_DEPTH = 10;

function byParent(comments: Comment[]): Map<number | null, Comment[]> {
  const map = new Map<number | null, Comment[]>();
  for (const comment of comments) {
    const list = map.get(comment.parent_id) ?? [];
    list.push(comment);
    map.set(comment.parent_id, list);
  }
  return map;
}

function CommentNode({ comment, grouped, depth }: { comment: Comment; grouped: Map<number | null, Comment[]>; depth: number }) {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState(false);
  const [replying, setReplying] = useState(false);
  const [attaching, setAttaching] = useState(false);
  const [asking, setAsking] = useState(false);
  const [deletingAttachment, setDeletingAttachment] = useState<CommentAttachment | null>(null);
  const canEdit = me.user.is_admin || comment.user_id === me.user.id;
  const replies = grouped.get(comment.id) ?? [];
  const refresh = () => client.invalidateQueries({ queryKey: ["comments"] });

  const fail = (error: unknown) =>
    toast(error instanceof Error ? error.message : t("Something went wrong. Please try again."), { tone: "bad" });

  const save = async (values: Values) => {
    await api.put(`${commentsApi}/${comment.id}`, { content: String(values.content) });
    await refresh();
    toast(t("Comment updated successfully"));
    setEditing(false);
  };
  const reply = async (values: Values) => {
    const target = targetOf(comment);
    const body: Record<string, unknown> = {
      content: String(values.content),
      parent_id: comment.id,
      is_internal: comment.is_internal,
    };
    if (target) body[target.key] = target.id;
    await api.post(commentsApi, body);
    await refresh();
    toast(t("Comment added successfully"));
    setReplying(false);
  };
  const remove = async () => {
    await api.del(`${commentsApi}/${comment.id}`);
    await refresh();
    toast(t("Comment deleted successfully"));
  };
  const attach = async (values: Values) => {
    await api.post(`${commentsApi}/${comment.id}/attachments`, toFormData(values));
    await refresh();
    toast(t("Attachment uploaded successfully"));
    setAttaching(false);
  };
  const removeAttachment = async () => {
    if (!deletingAttachment) return;
    try {
      await api.del(`/api/v1/comments/attachments/${deletingAttachment.id}`);
      await refresh();
      toast(t("Attachment deleted successfully"));
      setDeletingAttachment(null);
    } catch (error) {
      fail(error);
    }
  };

  if (depth >= MAX_DEPTH) {
    return <p className="muted">{t("Comment nesting too deep to display.")}</p>;
  }
  const lost =
    comment.reply_count > 0
      ? t("Are you sure you want to delete this comment? Its text is cleared and the replies stay.")
      : t("Are you sure you want to delete this comment? The comment and its attachments are lost.");
  return (
    <div className="stack small">
      <Card>
        <Stack>
          <Row between>
            <Row>
              <Avatar name={comment.author_full_name ?? comment.author ?? t("Unknown")} />
              <div>
                <strong data-raw="">{comment.author_full_name ?? comment.author ?? t("Unknown")}</strong>
                <div className="muted row">
                  <DateText value={comment.created_at} />
                  {comment.updated_at !== comment.created_at && (
                    <span title={t("Edited on")}>
                      · {t("edited")}
                    </span>
                  )}
                </div>
              </div>
            </Row>
            <Row>
              {canEdit && (
                <>
                  <Button small onClick={() => setEditing(true)} aria-label={t("Edit comment")}>{t("Edit")}</Button>
                  <Button small variant="danger" onClick={() => setAsking(true)} aria-label={t("Delete comment")}>{t("Delete")}</Button>
                </>
              )}
              <Button small onClick={() => setReplying(true)} aria-label={t("Reply to comment")}>{t("Reply")}</Button>
            </Row>
          </Row>
          <div className="muted row">
            <span>{targetTypeLabel(comment.target_type)}</span>
            <span aria-hidden="true">·</span>
            <Data>{comment.target_name}</Data>
            {comment.target_type === "quote" && (
              <>
                <span aria-hidden="true">·</span>
                {comment.is_internal ? <Badge>{t("Internal")}</Badge> : <Badge tone="info">{t("Visible to client")}</Badge>}
              </>
            )}
            {comment.is_client_comment && <Badge tone="info">{t("Client comment")}</Badge>}
          </div>
          {editing ? (
            <Form
              fields={[{ name: "content", label: t("Comment Content"), type: "textarea", required: true, mentions: true }]}
              values={{ content: comment.content }}
              submitLabel={t("Save")}
              cancelLabel={t("Cancel")}
              onCancel={() => setEditing(false)}
              onSubmit={save}
            />
          ) : (
            <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{comment.content}</p>
          )}
          {comment.attachments.length > 0 && (
            <Stack gap="small">
              {comment.attachments.map((attachment) => (
                <Row key={attachment.id} between>
                  <Row>
                    <a href={attachment.download_url} download>
                      <Data>{attachment.original_filename}</Data>
                    </a>
                    <span className="muted" data-raw="">{attachment.file_size_display}</span>
                  </Row>
                  {canEdit && (
                    <Button
                      small
                      variant="danger"
                      onClick={() => setDeletingAttachment(attachment)}
                      aria-label={t("Delete {name}", { name: attachment.original_filename })}
                    >
                      {t("Delete")}
                    </Button>
                  )}
                </Row>
              ))}
            </Stack>
          )}
          {canEdit && !attaching && (
            <div>
              <Button small onClick={() => setAttaching(true)}>{t("Add Attachment")}</Button>
            </div>
          )}
          {canEdit && attaching && (
            <Form
              fields={[
                {
                  name: "file",
                  label: t("File"),
                  type: "file",
                  required: true,
                  accept: ".png,.jpg,.jpeg,.gif,.pdf,.doc,.docx,.txt,.xls,.xlsx,.zip,.rar",
                  help: t("Max 10 MB. Images, PDFs, documents, spreadsheets, archives"),
                },
              ]}
              submitLabel={t("Upload")}
              cancelLabel={t("Cancel")}
              onCancel={() => setAttaching(false)}
              onSubmit={attach}
            />
          )}
          {replying && (
            <Form
              fields={[
                {
                  name: "content",
                  label: t("Your Reply"),
                  type: "textarea",
                  required: true,
                  mentions: true,
                  placeholder: t("Write your reply..."),
                  help: t("Type @ to mention a teammate."),
                },
              ]}
              submitLabel={t("Reply")}
              cancelLabel={t("Cancel")}
              onCancel={() => setReplying(false)}
              onSubmit={reply}
            />
          )}
        </Stack>
      </Card>
      {replies.length > 0 && (
        <div style={{ marginInlineStart: "1rem" }}>
          <Stack gap="small">
            {replies.map((child) => (
              <CommentNode key={child.id} comment={child} grouped={grouped} depth={depth + 1} />
            ))}
          </Stack>
        </div>
      )}
      <ConfirmDelete
        open={asking}
        title={t("Delete Comment")}
        lost={lost}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
      <ConfirmDelete
        open={deletingAttachment !== null}
        title={t("Delete Attachment")}
        lost={t("Are you sure you want to delete this attachment? The file is lost.")}
        onClose={() => setDeletingAttachment(null)}
        onDelete={removeAttachment}
      />
    </div>
  );
}

export default function CommentsPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [showForm, setShowForm] = useState(false);
  const [loaded, setLoaded] = useState<{ type: string; id: number } | null>(null);
  const [includeInternal, setIncludeInternal] = useState(true);
  const recent = useQuery({
    queryKey: ["comments", "recent"],
    queryFn: () => api.get<{ comments: Comment[] }>(`${commentsApi}/recent`, { limit: 50 }),
  });
  const target = useQuery({
    queryKey: ["comments", "target", loaded?.type, loaded?.id, includeInternal],
    enabled: loaded !== null,
    queryFn: () =>
      loaded
        ? api.get<{ comments: Comment[] }>(commentsApi, {
            [`${loaded.type}_id`]: loaded.id,
            include_replies: true,
            include_internal: includeInternal,
          })
        : Promise.resolve({ comments: [] }),
  });
  useLive("comment.", () => {
    void client.invalidateQueries({ queryKey: ["comments"] });
  });

  const active = loaded ? target : recent;
  const comments = active.data?.comments ?? [];
  const grouped = byParent(comments);
  const roots = grouped.get(null) ?? [];

  const post = async (values: Values) => {
    const type = String(values.target_type);
    const id = Number(values.target_id);
    if (!Number.isInteger(id) || id <= 0) {
      const text = t("Enter the number of the project, task or quote.");
      throw new ApiError(422, text, "", { target_id: text });
    }
    const body: Record<string, unknown> = {
      content: String(values.content),
      is_internal: Boolean(values.is_internal),
    };
    body[`${type}_id`] = id;
    await api.post(commentsApi, body);
    await client.invalidateQueries({ queryKey: ["comments"] });
    toast(t("Comment added successfully"));
    setShowForm(false);
    setIncludeInternal(true);
    setLoaded({ type, id });
  };

  const showTarget = (values: Values) => {
    const id = Number(values.target_id);
    if (!Number.isInteger(id) || id <= 0) {
      const text = t("Enter the number of the project, task or quote.");
      throw new ApiError(422, text, "", { target_id: text });
    }
    setIncludeInternal(Boolean(values.include_internal));
    setLoaded({ type: String(values.target_type), id });
  };

  return (
    <Stack gap="large">
      <PageHead title={t("Comments")} sub={t("Discussion on projects, tasks and quotes")} />
      <Card
        title={t("Comments")}
        actions={<Button variant="primary" onClick={() => setShowForm(true)}>{t("Add Comment")}</Button>}
      >
        <Stack>
          {showForm && (
            <Form
              fields={[
                { name: "target_type", label: t("Comment on"), type: "choice", required: true, options: targetTypes() },
                {
                  name: "target_id",
                  label: t("Number"),
                  type: "text",
                  required: true,
                  help: t("The number of the project, task or quote."),
                },
                {
                  name: "content",
                  label: t("Your Comment"),
                  type: "textarea",
                  required: true,
                  mentions: true,
                  placeholder: t("Share your thoughts, updates, or questions..."),
                  help: t("Type @ to mention a teammate. You can use line breaks to format your comment."),
                },
                {
                  name: "is_internal",
                  label: t("Internal comment"),
                  type: "switch",
                  help: t("Only your team sees an internal comment."),
                },
              ]}
              values={{ target_type: loaded?.type ?? "project", target_id: loaded ? String(loaded.id) : "", is_internal: true }}
              submitLabel={t("Post Comment")}
              cancelLabel={t("Cancel")}
              onCancel={() => setShowForm(false)}
              onSubmit={post}
            />
          )}
          <ErrorBox error={active.error} retry={() => void active.refetch()} />
          {active.isPending && <Loading />}
          {active.data && !comments.length && (
            <EmptyState
              title={t("No comments yet")}
              text={t("Start the conversation by adding the first comment.")}
            >
              <Button variant="primary" onClick={() => setShowForm(true)}>{t("Add First Comment")}</Button>
            </EmptyState>
          )}
          {roots.map((comment) => (
            <CommentNode key={comment.id} comment={comment} grouped={grouped} depth={0} />
          ))}
        </Stack>
      </Card>
      <Card title={t("Show Comments For")}>
        <Form
          key={loaded ? `${loaded.type}-${loaded.id}-${includeInternal}` : "recent"}
          fields={[
            { name: "target_type", label: t("Comment on"), type: "choice", required: true, options: targetTypes() },
            {
              name: "target_id",
              label: t("Number"),
              type: "text",
              required: true,
              help: t("The number of the project, task or quote."),
            },
            {
              name: "include_internal",
              label: t("Include internal comments"),
              type: "switch",
              help: t("Show internal comments on quotes."),
            },
          ]}
          values={{
            target_type: loaded?.type ?? "project",
            target_id: loaded ? String(loaded.id) : "",
            include_internal: includeInternal,
          }}
          submitLabel={t("Show Comments")}
          cancelLabel={t("Show Recent Comments")}
          onCancel={() => {
            setLoaded(null);
            setIncludeInternal(true);
          }}
          onSubmit={showTarget}
        />
      </Card>
    </Stack>
  );
}
