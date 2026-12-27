// New or edit a bill template: its name, description and the look it prints with.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { useSees,
  api,
  Button,
  Card,
  ConfirmDelete,
  DateText,
  Dialog,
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
import { PdfFrame, postPdf } from "./parts.tsx";
import type { LookTemplateInput, LookTemplateReply } from "./types/index.ts";

const fields: Field[] = [
  { name: "name", label: t("Name"), type: "text", required: true, maxLength: 120 },
  { name: "description", label: t("Description"), type: "text", maxLength: 255 },
  {
    name: "preset",
    label: t("Look"),
    type: "choice",
    placeholder: t("Same as the office look"),
    options: [
      { value: "classic", label: t("Classic") },
      { value: "modern", label: t("Modern") },
      { value: "minimal", label: t("Minimal") },
      { value: "warm", label: t("Warm") },
    ],
  },
  {
    name: "accent",
    label: t("Accent colour"),
    type: "text",
    placeholder: "#1b4d89",
    help: t("Six hex digits, like #1b4d89. Leave empty for the colour of the look."),
  },
  {
    name: "font",
    label: t("Letters"),
    type: "choice",
    options: [
      { value: "", label: t("Same as the look") },
      { value: "sans", label: t("Sans serif") },
      { value: "serif", label: t("Serif") },
    ],
  },
];

export default function TemplateEdit() {
  const sees = useSees();
  const { id } = useParams();
  const numeric = id ? Number(id) : null;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const [draft, setDraft] = useState<Values | null>(null);
  const [preview, setPreview] = useState<{ open: boolean; url: string | null; error: unknown; busy: boolean }>({
    open: false,
    url: null,
    error: null,
    busy: false,
  });
  const q = useQuery({
    queryKey: ["design", "template-record", numeric],
    queryFn: () => api.get<LookTemplateReply>(`/api/v1/invoice-look-templates/${numeric}`),
    enabled: numeric !== null,
  });

  if (numeric !== null && q.isPending) return <Loading />;
  if (numeric !== null && (q.error || !q.data)) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  const template = q.data?.template;

  const values: Values = template
    ? {
        name: template.name,
        description: template.description ?? "",
        preset: template.look.preset ?? "",
        accent: template.look.accent ?? "",
        font: template.look.font ?? "",
      }
    : { name: "", description: "", preset: "", accent: "", font: "" };

  const input = (next: Values): LookTemplateInput => ({
    name: String(next.name ?? ""),
    description: String(next.description ?? ""),
    html: template?.html ?? null,
    look: {
      preset: next.preset ? String(next.preset) : undefined,
      accent: next.accent ? String(next.accent) : undefined,
      font: next.font ? String(next.font) : undefined,
    },
  });

  const showPreview = async () => {
    const current = draft ?? values;
    setPreview({ open: true, url: null, error: null, busy: true });
    try {
      const blob = template?.html.trim()
        ? await postPdf("/api/v1/invoice-look-templates/preview-pdf", { html: template.html, size: "A4" })
        : await postPdf("/api/v1/bill-design/preview", {
            preset: String(current.preset ?? ""),
            accent: String(current.accent ?? ""),
            font: String(current.font ?? ""),
            size: "A4",
          });
      setPreview((old) => {
        if (old.url) URL.revokeObjectURL(old.url);
        return { ...old, url: URL.createObjectURL(blob), busy: false };
      });
    } catch (e) {
      setPreview((old) => ({ ...old, error: e, busy: false }));
    }
  };

  const closePreview = () => {
    setPreview((old) => {
      if (old.url) URL.revokeObjectURL(old.url);
      return { open: false, url: null, error: null, busy: false };
    });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={template ? t("Edit bill template") : t("New bill template")}
        sub={template ? <span data-raw="">{template.name}</span> : t("Give the template a name and the look it prints with.")}
        back={{ to: "/bill-design/templates", label: t("Bill templates") }}
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          onChange={setDraft}
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/bill-design/templates")}
          onSubmit={async (next) => {
            const body = input(next);
            const reply = numeric !== null
              ? await api.put<LookTemplateReply>(`/api/v1/invoice-look-templates/${numeric}`, body)
              : await api.post<LookTemplateReply>("/api/v1/invoice-look-templates", body);
            await Promise.all([
              client.invalidateQueries({ queryKey: ["design", "templates"] }),
              client.invalidateQueries({ queryKey: ["design", "template-record", reply.template.id] }),
            ]);
            toast(t("Template saved"));
            await navigate(`/bill-design/templates/${reply.template.id}`);
          }}
        />
      </Card>
      {template && (
        <Card title={t("Template")}>
          <Stack>
            <p>{t("Version {n}", { n: template.version_number })} · {t("Updated")}: <DateText value={template.updated_at} /></p>
            <p>
              {t("Used by")}:{" "}
              {template.used_by.length ? <span data-raw="">{template.used_by.join(", ")}</span> : t("Not used")}
            </p>
            {template.html.trim() && (
              <p className="muted">
                {t("This template prints from its HTML and CSS. The look above is used only when it has no HTML.")}
              </p>
            )}
            <div className="row">
              {sees.prices && <Button onClick={() => void showPreview()}>{t("Preview PDF")}</Button>}
              <a className="btn" href={`/api/v1/invoice-look-templates/${template.id}/download`}>{t("Download")}</a>
              <Button
                onClick={async () => {
                  const reply = await api.post<LookTemplateReply>(`/api/v1/invoice-look-templates/${template.id}/duplicate`, {});
                  await client.invalidateQueries({ queryKey: ["design", "templates"] });
                  toast(t("Template copied"));
                  await navigate(`/bill-design/templates/${reply.template.id}`);
                }}
              >
                {t("Duplicate")}
              </Button>
              <Button variant="danger" onClick={() => setAsking(true)}>{t("Delete")}</Button>
            </div>
          </Stack>
        </Card>
      )}
      <ConfirmDelete
        open={asking}
        title={t("Delete this template?")}
        lost={t("The template is removed. The default and legal entities that use it print with the Visual layout.")}
        onClose={() => setAsking(false)}
        onDelete={async () => {
          if (!template) return;
          await api.del(`/api/v1/invoice-look-templates/${template.id}`);
          await Promise.all([
            client.invalidateQueries({ queryKey: ["design", "templates"] }),
            client.invalidateQueries({ queryKey: ["settings", "bill_design"] }),
          ]);
          toast(t("Template deleted"));
          await navigate("/bill-design/templates");
        }}
      />
      <Dialog
        open={preview.open}
        wide
        title={t("PDF preview")}
        onClose={closePreview}
        actions={<Button onClick={closePreview}>{t("Close preview")}</Button>}
      >
        <Stack>
          <ErrorBox error={preview.error} retry={() => void showPreview()} />
          {preview.busy && <Loading />}
          {preview.url && !preview.busy && <PdfFrame url={preview.url} title={t("Bill preview")} height="28rem" />}
        </Stack>
      </Dialog>
    </Stack>
  );
}
