import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { useSees,
  api, Badge, Button, Card, ConfirmDelete, DateText, Dialog, ErrorBox, Facts, Form, Grid, LinkButton, Loading, Money,
  Num, PageHead, Row, Stack, StatTile, t, toFormData, useLive, useToast, type Values,
} from "../../kit";
import { approvalLabel, itemText, pageSizes, quotesApi, StatusBadge } from "./parts.tsx";
import type { Quote, QuoteAttachment, QuoteImage, QuoteVersion } from "./types/index.ts";

interface CommentRow {
  id: number;
  content: string;
  parent_id: number | null;
  author: string | null;
  author_full_name: string | null;
  created_at: string;
  is_internal: boolean;
  replies?: CommentRow[];
}

type DetailAnswer = { quote: Quote; attachments: QuoteAttachment[]; images: QuoteImage[]; versions: QuoteVersion[] };

function Comments({ quoteId }: { quoteId: number }) {
  const client = useQueryClient();
  const toast = useToast();
  const [adding, setAdding] = useState(false);
  const [replyTo, setReplyTo] = useState<number | null>(null);
  const [deleting, setDeleting] = useState<number | null>(null);
  const query = useQuery({
    queryKey: ["quotes", "comments", quoteId],
    queryFn: () => api.get<{ comments: CommentRow[] }>("/api/v1/comments", { quote_id: quoteId, include_replies: "true", include_internal: "true" }),
  });
  const comments = query.data?.comments ?? [];
  const top = comments.filter((c) => c.parent_id === null);
  const repliesOf = (id: number) => comments.filter((c) => c.parent_id === id);

  const post = async (values: Values, parentId: number | null) => {
    await api.post("/api/v1/comments", {
      quote_id: quoteId,
      parent_id: parentId,
      content: String(values.content ?? ""),
      is_internal: Boolean(values.is_internal),
    });
    setAdding(false);
    setReplyTo(null);
    await client.invalidateQueries({ queryKey: ["quotes", "comments", quoteId] });
    toast(t("Comment added"));
  };
  const remove = async (id: number) => {
    await api.del(`/api/v1/comments/${id}`);
    setDeleting(null);
    await client.invalidateQueries({ queryKey: ["quotes", "comments", quoteId] });
    toast(t("Comment deleted"));
  };
  const author = (c: CommentRow) => c.author_full_name || c.author || t("Unknown");

  return (
    <Card title={t("Comments")} actions={<Button small onClick={() => setAdding(true)}>{t("Add Comment")}</Button>}>
      <Stack>
        {comments.length === 0 && <p className="muted">{t("No comments yet. Start the conversation by adding the first comment.")}</p>}
        {top.map((comment) => (
          <div key={comment.id} className="card">
            <Stack gap="small">
              <Row between>
                <strong data-raw="">{author(comment)}</strong>
                <Row>
                  {comment.is_internal ? <Badge tone="info">{t("Internal")}</Badge> : <Badge tone="good">{t("Client Visible")}</Badge>}
                  <DateText value={comment.created_at} />
                </Row>
              </Row>
              <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{comment.content}</p>
              <Row>
                <Button small onClick={() => setReplyTo(comment.id)}>{t("Reply")}</Button>
                <Button small variant="danger" onClick={() => setDeleting(comment.id)}>{t("Delete")}</Button>
              </Row>
              {repliesOf(comment.id).map((reply) => (
                <div key={reply.id} style={{ marginInlineStart: "1rem", borderInlineStart: "2px solid var(--line)", paddingInlineStart: "0.75rem" }}>
                  <Stack gap="small">
                    <Row between>
                      <strong data-raw="">{author(reply)}</strong>
                      <Row>
                        {reply.is_internal && <Badge tone="info">{t("Internal")}</Badge>}
                        <DateText value={reply.created_at} />
                      </Row>
                    </Row>
                    <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{reply.content}</p>
                    <Button small variant="danger" onClick={() => setDeleting(reply.id)}>{t("Delete")}</Button>
                  </Stack>
                </div>
              ))}
            </Stack>
          </div>
        ))}
      </Stack>
      <Dialog title={t("Add Comment")} open={adding} onClose={() => setAdding(false)}>
        {adding && (
          <Form
            fields={[
              { name: "content", label: t("Your Comment"), type: "textarea", required: true, placeholder: t("Share your thoughts, updates, or questions...") },
              { name: "is_internal", label: t("Internal comment (not visible to client)"), type: "switch" },
            ]}
            values={{ is_internal: true }}
            submitLabel={t("Post Comment")}
            onCancel={() => setAdding(false)}
            onSubmit={(values) => post(values, null)}
            noGuard
          />
        )}
      </Dialog>
      <Dialog title={t("Reply")} open={replyTo !== null} onClose={() => setReplyTo(null)}>
        {replyTo !== null && (
          <Form
            fields={[
              { name: "content", label: t("Write a reply..."), type: "textarea", required: true },
              { name: "is_internal", label: t("Internal"), type: "switch" },
            ]}
            values={{ is_internal: true }}
            submitLabel={t("Reply")}
            onCancel={() => setReplyTo(null)}
            onSubmit={(values) => post(values, replyTo)}
            noGuard
          />
        )}
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete comment")}
        lost={t("The comment and its replies are removed.")}
        onClose={() => setDeleting(null)}
        onDelete={() => (deleting !== null ? remove(deleting) : Promise.resolve())}
      />
    </Card>
  );
}

export default function QuoteDetail() {
  const sees = useSees();
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const base = `${quotesApi}/${encodeURIComponent(id)}`;
  const query = useQuery({ queryKey: ["quotes", "one", id], queryFn: () => api.get<DetailAnswer>(base) });
  useLive("quote.", () => void query.refetch());
  const [error, setError] = useState<unknown>(null);
  const [size, setSize] = useState("A4");
  const [emailOpen, setEmailOpen] = useState(false);
  const [approveOpen, setApproveOpen] = useState(false);
  const [rejectApprovalOpen, setRejectApprovalOpen] = useState(false);
  const [rejectOpen, setRejectOpen] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [templateOpen, setTemplateOpen] = useState(false);
  const [attachmentOpen, setAttachmentOpen] = useState(false);
  const [imageOpen, setImageOpen] = useState(false);
  const [editingImage, setEditingImage] = useState<QuoteImage | null>(null);
  const [removingAttachment, setRemovingAttachment] = useState<QuoteAttachment | null>(null);
  const [removingImage, setRemovingImage] = useState<QuoteImage | null>(null);

  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const { quote, attachments, images, versions } = query.data;
  const money = (value: number | null) => <Money value={value} currency={quote.currency_code} />;
  const rate = (value: number | null) => <Money value={value} currency={quote.currency_code} rate />;

  const refresh = async () => {
    await query.refetch();
    await client.invalidateQueries({ queryKey: ["quotes", "list"] });
  };
  const act = async (work: () => Promise<unknown>, done: string) => {
    setError(null);
    try {
      await work();
      await refresh();
      toast(done);
      return true;
    } catch (problem) {
      setError(problem);
      return false;
    }
  };
  const actAndClose = async (setOpen: (open: boolean) => void, work: () => Promise<unknown>, done: string) => {
    if (await act(work, done)) setOpen(false);
  };
  const post = (path: string, body: unknown = {}) => api.post(`${base}/${path}`, body);
  const duplicate = async () => {
    setError(null);
    try {
      const reply = await api.post<{ quote: Quote }>(`${base}/duplicate`, {});
      await client.invalidateQueries({ queryKey: ["quotes"] });
      toast(t("Quote duplicated successfully"));
      await navigate(`/quotes/${reply.quote.id}`);
    } catch (problem) {
      setError(problem);
    }
  };
  const sendEmail = async (values: Values) => {
    await api.post(`${base}/send-email`, {
      recipient_email: values.recipient_email || null,
      custom_message: values.custom_message || null,
    });
    setEmailOpen(false);
    toast(t("Quote email sent successfully"));
  };
  const uploadFile = (path: string, values: Values, done: string, close: (open: boolean) => void) =>
    actAndClose(close, () => api.post(`${base}/${path}`, toFormData(values)), done);

  return (
    <Stack gap="large">
      <PageHead
        title={quote.title}
        raw
        sub={<span data-raw="">{quote.quote_number}</span>}
        back={{ to: "/quotes", label: t("Quotes") }}
        actions={
          <Row>
            {quote.is_draft && <LinkButton to={`/quotes/${quote.id}/edit`} variant="primary">{t("Edit Quote")}</LinkButton>}
            <Button onClick={() => setTemplateOpen(true)}>{t("Save as Template")}</Button>
            <Button onClick={() => void duplicate()}>{t("Duplicate")}</Button>
            <label>
              <span className="sr-only">{t("Paper size")}</span>
              <select aria-label={t("Paper size")} value={size} onChange={(event) => setSize(event.target.value)}>
                {pageSizes().map((option) => (
                  <option key={option.value} value={option.value}>{option.label}</option>
                ))}
              </select>
            </label>
            {sees.prices && <a className="btn primary" href={`${base}/pdf?size=${encodeURIComponent(size)}`} download>{t("Export PDF")}</a>}
            <Button onClick={() => setEmailOpen(true)}>{t("Send Email")}</Button>
          </Row>
        }
      />
      {Boolean(error) && <ErrorBox error={error} />}
      <Grid min={11}>
        <StatTile label={t("Status")} value={<StatusBadge status={quote.status} />} />
        <StatTile label={t("Client")} value={<span data-raw="">{quote.client_name}</span>} />
        <StatTile label={t("Total")} value={money(quote.total_amount)} />
        <StatTile label={t("Valid Until")} value={<DateText value={quote.valid_until} />} />
      </Grid>

      <Grid min={20}>
        <Stack gap="large">
          <Card title={t("Quote Details")}>
            <Stack>
              {quote.description && <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{quote.description}</p>}
              <Facts
                items={[
                  [t("Status"), <StatusBadge key="s" status={quote.status} />],
                  [t("Client"), <span key="c" data-raw="">{quote.client_name}</span>],
                  [t("Payment Terms"), <span key="p" data-raw="">{quote.payment_terms ?? "—"}</span>],
                  [t("Currency"), <span key="cur" data-raw="">{quote.currency_code}</span>],
                  [t("Visible to client"), quote.visible_to_client ? <Badge key="v" tone="good">{t("Yes")}</Badge> : <Badge key="v">{t("No")}</Badge>],
                  [t("Created"), <DateText key="created" value={quote.created_at} />],
                  [t("Sent At"), <DateText key="sent" value={quote.sent_at} />],
                  [t("Accepted At"), <DateText key="accepted" value={quote.accepted_at} />],
                ]}
              />
              {quote.notes && (
                <div>
                  <h3>{t("Internal Notes")}</h3>
                  <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{quote.notes}</p>
                </div>
              )}
              {quote.terms && (
                <div>
                  <h3>{t("Terms and Conditions")}</h3>
                  <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{quote.terms}</p>
                </div>
              )}
            </Stack>
          </Card>

          <Card title={t("Quote Items")}>
            {quote.items.length === 0 ? (
              <p className="muted">{t("No lines yet. Add the first one.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Description")}</th>
                      <th scope="col" className="end">{t("Quantity")}</th>
                      <th scope="col" className="end">{t("Unit Price")}</th>
                      <th scope="col" className="end">{t("Total")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {quote.items.map((item) => (
                      <tr key={item.id}>
                        <td data-label={t("Description")}>
                          <span data-raw="">{itemText(item)}</span>
                          {item.unit && <span className="muted"> · <span data-raw="">{item.unit}</span></span>}
                        </td>
                        <td data-label={t("Quantity")} className="end"><Num value={item.quantity} decimals={2} /></td>
                        <td data-label={t("Unit Price")} className="end">{rate(item.unit_price)}</td>
                        <td data-label={t("Total")} className="end">{money(item.total_amount)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
            <Stack gap="small">
              <Row between><span>{t("Subtotal")}</span><span>{money(quote.subtotal)}</span></Row>
              {quote.discount_value > 0 && (
                <>
                  <Row between>
                    <span>
                      {t("Discount")}
                      {quote.discount_type === "percentage" && <span data-fmt=""> ({quote.discount_amount}%)</span>}
                      {quote.coupon_code && <span data-raw=""> · {quote.coupon_code}</span>}
                      {quote.discount_reason && <span className="muted" data-raw=""> ({quote.discount_reason})</span>}
                    </span>
                    <span>-{money(quote.discount_value)}</span>
                  </Row>
                  <Row between><span>{t("Subtotal After Discount")}</span><span>{money(quote.subtotal_after_discount)}</span></Row>
                </>
              )}
              {quote.tax_rate > 0 && (
                <Row between>
                  <span>{t("Tax")} <span data-fmt="">({quote.tax_rate}%)</span></span>
                  <span>{money(quote.tax_amount)}</span>
                </Row>
              )}
              <Row between>
                <strong>{t("Total")}</strong>
                <strong>{money(quote.total_amount)}</strong>
              </Row>
            </Stack>
          </Card>

          {quote.project_id !== null && (
            <Card title={t("Related Project")}>
              <LinkButton to={`/projects/${quote.project_id}`}>{t("View Project")}</LinkButton>
            </Card>
          )}

          <Card title={t("Attachments")} actions={<Button small onClick={() => setAttachmentOpen(true)}>{t("Upload Attachment")}</Button>}>
            <Stack>
              {attachments.length === 0 && <p className="muted">{t("No attachments yet.")}</p>}
              {attachments.map((attachment) => (
                <Row key={attachment.id} between>
                  <span>
                    <span data-raw="">{attachment.original_filename}</span>
                    <span className="muted"> · {attachment.file_size_display}</span>
                    {attachment.description && <span className="muted" data-raw=""> · {attachment.description}</span>}
                    {attachment.is_visible_to_client && <Badge tone="good">{t("Client Visible")}</Badge>}
                  </span>
                  <Row>
                    {sees.prices && <a className="btn small" href={attachment.download_url} download>{t("Download")}</a>}
                    <Button small variant="danger" onClick={() => setRemovingAttachment(attachment)}>{t("Delete")}</Button>
                  </Row>
                </Row>
              ))}
            </Stack>
          </Card>

          <Card title={t("Decorative Images")} actions={<Button small onClick={() => setImageOpen(true)}>{t("Upload Image")}</Button>}>
            <Stack>
              {images.length === 0 && <p className="muted">{t("No images yet.")}</p>}
              {images.map((image) => (
                <Row key={image.id} between>
                  <Row>
                    <img
                      src={`${base}/images/${image.id}/base64`}
                      alt={image.original_filename}
                      style={{ maxWidth: "4rem", maxHeight: "4rem", border: "1px solid var(--line)", borderRadius: "var(--radius)" }}
                    />
                    <span>
                      <span data-raw="">{image.original_filename}</span>
                      <span className="muted" data-fmt=""> · {image.position_x}, {image.position_y} · z {image.z_index}</span>
                    </span>
                  </Row>
                  <Row>
                    <Button small onClick={() => setEditingImage(image)}>{t("Edit")}</Button>
                    <Button small variant="danger" onClick={() => setRemovingImage(image)}>{t("Delete")}</Button>
                  </Row>
                </Row>
              ))}
            </Stack>
          </Card>

          {versions.length > 0 && (
            <Card title={t("Versions")}>
              <Stack gap="small">
                {versions.map((version) => (
                  <Row key={version.id} between>
                    <span>
                      <strong>{t("Version {number}", { number: version.version_number })}</strong>
                      {version.change_summary && <span className="muted" data-raw=""> · {version.change_summary}</span>}
                    </span>
                    <span className="muted"><span data-raw="">{version.changer ?? ""}</span> · <DateText value={version.changed_at} /></span>
                  </Row>
                ))}
              </Stack>
            </Card>
          )}
        </Stack>

        <Stack gap="large">
          <Card title={t("Actions")}>
            <Stack>
              {quote.requires_approval && (
                <Card title={t("Approval Status")}>
                  <Stack gap="small">
                    <Badge tone={quote.approval_status === "approved" ? "good" : quote.approval_status === "rejected" ? "bad" : "warn"}>
                      {approvalLabel(quote.approval_status)}
                    </Badge>
                    {quote.approval_status === "approved" && (
                      <p>
                        {t("Approved by")} <span data-raw="">{quote.approver_name ?? "—"}</span> <DateText value={quote.approved_at} />
                      </p>
                    )}
                    {quote.approval_status === "rejected" && (
                      <>
                        <p>
                          {t("Rejected by")} <span data-raw="">{quote.rejecter_name ?? "—"}</span> <DateText value={quote.rejected_at} />
                        </p>
                        {quote.rejection_reason && <p data-raw="">{quote.rejection_reason}</p>}
                      </>
                    )}
                    {quote.is_draft && quote.approval_status === "not_required" && (
                      <Button onClick={() => void act(() => post("request-approval"), t("Approval requested successfully"))}>{t("Request Approval")}</Button>
                    )}
                    {quote.is_draft && quote.approval_status === "rejected" && (
                      <Button onClick={() => void act(() => post("request-approval"), t("Approval requested successfully"))}>{t("Request Approval Again")}</Button>
                    )}
                    {quote.approval_status === "pending" && (
                      <Row>
                        <Button onClick={() => setApproveOpen(true)}>{t("Approve")}</Button>
                        <Button variant="danger" onClick={() => setRejectApprovalOpen(true)}>{t("Reject")}</Button>
                      </Row>
                    )}
                  </Stack>
                </Card>
              )}
              {quote.is_draft && quote.can_be_sent && (
                <Button variant="primary" onClick={() => void act(() => post("send"), t("Quote sent successfully"))}>{t("Send Quote")}</Button>
              )}
              {quote.can_be_accepted && (
                <LinkButton to={`/quotes/${quote.id}/accept`}>{t("Accept Quote")}</LinkButton>
              )}
              {(quote.is_draft || quote.is_sent) && (
                <Button variant="danger" onClick={() => setRejectOpen(true)}>{t("Reject Quote")}</Button>
              )}
              {(quote.is_draft || quote.is_rejected) && (
                <Button variant="danger" onClick={() => setDeleteOpen(true)}>{t("Delete Quote")}</Button>
              )}
            </Stack>
          </Card>
          <Comments quoteId={quote.id} />
        </Stack>
      </Grid>

      <Dialog title={t("Send Quote via Email")} open={emailOpen} onClose={() => setEmailOpen(false)}>
        {emailOpen && (
          <Form
            fields={[
              { name: "recipient_email", label: t("Recipient Email"), type: "text", required: true },
              { name: "custom_message", label: t("Custom Message (Optional)"), type: "textarea", placeholder: t("Add a custom message to the email...") },
            ]}
            values={{ recipient_email: quote.client_email ?? "", custom_message: "" }}
            submitLabel={t("Send Email")}
            onCancel={() => setEmailOpen(false)}
            onSubmit={sendEmail}
            noGuard
          />
        )}
      </Dialog>

      <Dialog title={t("Approve Quote")} open={approveOpen} onClose={() => setApproveOpen(false)}>
        {approveOpen && (
          <Form
            fields={[{ name: "notes", label: t("Notes (Optional)"), type: "textarea", placeholder: t("Add approval notes...") }]}
            submitLabel={t("Approve")}
            cancelLabel={t("Cancel")}
            onCancel={() => setApproveOpen(false)}
            onSubmit={(values) => actAndClose(setApproveOpen, () => post("approve", { notes: values.notes || null }), t("Quote approved successfully"))}
            noGuard
          />
        )}
      </Dialog>

      <Dialog title={t("Reject Quote Approval")} open={rejectApprovalOpen} onClose={() => setRejectApprovalOpen(false)}>
        {rejectApprovalOpen && (
          <Form
            fields={[{ name: "reason", label: t("Rejection Reason"), type: "textarea", required: true, placeholder: t("Please provide a reason for rejection...") }]}
            submitLabel={t("Reject")}
            cancelLabel={t("Cancel")}
            onCancel={() => setRejectApprovalOpen(false)}
            onSubmit={(values) => actAndClose(setRejectApprovalOpen, () => post("reject-approval", { reason: values.reason }), t("Quote approval rejected"))}
            noGuard
          />
        )}
      </Dialog>

      <Dialog
        title={t("Reject Quote")}
        open={rejectOpen}
        onClose={() => setRejectOpen(false)}
        actions={
          <>
            <Button onClick={() => setRejectOpen(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => void actAndClose(setRejectOpen, () => post("reject"), t("Quote rejected"))}>{t("Reject")}</Button>
          </>
        }
      >
        <p>{t("Are you sure you want to reject this quote?")}</p>
      </Dialog>

      <Dialog title={t("Save as Template")} open={templateOpen} onClose={() => setTemplateOpen(false)}>
        {templateOpen && (
          <Form
            fields={[
              { name: "name", label: t("Template Name"), type: "text", required: true, placeholder: t("e.g., Standard consulting quote") },
              { name: "description", label: t("Description"), type: "textarea" },
              { name: "is_public", label: t("Make template public"), type: "switch" },
            ]}
            submitLabel={t("Save Template")}
            cancelLabel={t("Cancel")}
            onCancel={() => setTemplateOpen(false)}
            onSubmit={(values) => actAndClose(setTemplateOpen, () => post("save-template", values), t("Template saved successfully"))}
            noGuard
          />
        )}
      </Dialog>

      <ConfirmDelete
        open={removingAttachment !== null}
        title={t("Delete attachment")}
        lost={t("The attachment is removed from the quote and its file is deleted. This cannot be undone.")}
        onClose={() => setRemovingAttachment(null)}
        onDelete={() => (removingAttachment
          ? act(() => api.del(`/api/v1/quotes/attachments/${removingAttachment.id}`), t("Attachment deleted successfully")).then(() => setRemovingAttachment(null))
          : Promise.resolve())}
      />
      <ConfirmDelete
        open={removingImage !== null}
        title={t("Delete image")}
        lost={t("The decorative image is removed from the quote and its file is deleted. This cannot be undone.")}
        onClose={() => setRemovingImage(null)}
        onDelete={() => (removingImage
          ? act(() => api.del(`${base}/images/${removingImage.id}`), t("Image deleted successfully")).then(() => setRemovingImage(null))
          : Promise.resolve())}
      />

      <Dialog title={t("Upload Attachment")} open={attachmentOpen} onClose={() => setAttachmentOpen(false)}>
        {attachmentOpen && (
          <Form
            fields={[
              { name: "file", label: t("File"), type: "file", required: true, accept: ".pdf,.png,.jpg,.jpeg,.gif,.doc,.docx,.txt,.xls,.xlsx,.zip,.rar" },
              { name: "description", label: t("Description"), type: "text" },
              { name: "is_visible_to_client", label: t("Visible to client"), type: "switch" },
            ]}
            submitLabel={t("Upload")}
            cancelLabel={t("Cancel")}
            onCancel={() => setAttachmentOpen(false)}
            onSubmit={(values) => uploadFile("attachments", values, t("Attachment uploaded successfully"), setAttachmentOpen)}
            noGuard
          />
        )}
      </Dialog>

      <Dialog title={t("Upload Image")} open={imageOpen} onClose={() => setImageOpen(false)}>
        {imageOpen && (
          <Form
            fields={[
              { name: "file", label: t("Image"), type: "file", required: true, accept: ".png,.jpg,.jpeg,.gif,.webp" },
              { name: "position_x", label: t("Position X (mm)"), type: "number" },
              { name: "position_y", label: t("Position Y (mm)"), type: "number" },
              { name: "width", label: t("Width (mm)"), type: "number" },
              { name: "height", label: t("Height (mm)"), type: "number" },
              { name: "opacity", label: t("Opacity (0 to 1)"), type: "number" },
              { name: "z_index", label: t("Layer Order"), type: "number" },
            ]}
            values={{ position_x: 0, position_y: 0, opacity: 1, z_index: 0 }}
            submitLabel={t("Upload")}
            cancelLabel={t("Cancel")}
            onCancel={() => setImageOpen(false)}
            onSubmit={(values) => uploadFile("images", values, t("Image uploaded successfully"), setImageOpen)}
            noGuard
          />
        )}
      </Dialog>

      <Dialog title={t("Edit Image")} open={editingImage !== null} onClose={() => setEditingImage(null)}>
        {editingImage && (
          <Form
            fields={[
              { name: "position_x", label: t("Position X (mm)"), type: "number" },
              { name: "position_y", label: t("Position Y (mm)"), type: "number" },
              { name: "width", label: t("Width (mm)"), type: "number" },
              { name: "height", label: t("Height (mm)"), type: "number" },
              { name: "opacity", label: t("Opacity (0 to 1)"), type: "number" },
              { name: "z_index", label: t("Layer Order"), type: "number" },
            ]}
            values={{
              position_x: editingImage.position_x,
              position_y: editingImage.position_y,
              width: editingImage.width ?? "",
              height: editingImage.height ?? "",
              opacity: editingImage.opacity,
              z_index: editingImage.z_index,
            }}
            submitLabel={t("Save")}
            cancelLabel={t("Cancel")}
            onCancel={() => setEditingImage(null)}
            onSubmit={(values) =>
              actAndClose(
                (open) => { if (!open) setEditingImage(null); },
                () => api.put(`${base}/images/${editingImage.id}`, values),
                t("Image updated successfully"),
              )
            }
            noGuard
          />
        )}
      </Dialog>

      <ConfirmDelete
        open={deleteOpen}
        title={t("Delete Quote")}
        lost={t("Are you sure you want to delete this quote? This action cannot be undone.")}
        onClose={() => setDeleteOpen(false)}
        onDelete={async () => {
          await api.post(`${base}/delete`, {});
          await client.invalidateQueries({ queryKey: ["quotes"] });
          toast(t("Quote deleted successfully"));
          await navigate("/quotes");
        }}
      />
    </Stack>
  );
}
