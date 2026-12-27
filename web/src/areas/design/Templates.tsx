// The saved bill templates: their names, the look each prints with and who uses them.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSees,
  api,
  Badge,
  Button,
  Card,
  DateText,
  Dialog,
  ErrorBox,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import { PdfFrame, postPdf } from "./parts.tsx";
import type { LookTemplate, LookTemplateList, LookTemplateReply } from "./types/index.ts";

export default function Templates() {
  const sees = useSees();
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({ queryKey: ["design", "templates"], queryFn: () => api.get<LookTemplateList>("/api/v1/invoice-look-templates") });
  const [preview, setPreview] = useState<{ template: LookTemplate | null; url: string | null; error: unknown; busy: boolean }>({
    template: null,
    url: null,
    error: null,
    busy: false,
  });

  const duplicate = async (template: LookTemplate) => {
    try {
      await api.post<LookTemplateReply>(`/api/v1/invoice-look-templates/${template.id}/duplicate`, {});
      await client.invalidateQueries({ queryKey: ["design", "templates"] });
      toast(t("Template copied"));
    } catch (e) {
      toast(e instanceof Error ? e.message : t("The template could not be copied."), { tone: "bad" });
    }
  };

  const showPreview = async (template: LookTemplate) => {
    setPreview({ template, url: null, error: null, busy: true });
    try {
      const blob = template.html.trim()
        ? await postPdf("/api/v1/invoice-look-templates/preview-pdf", { html: template.html, size: "A4" })
        : await postPdf("/api/v1/bill-design/preview", {
            preset: template.look.preset ?? "",
            accent: template.look.accent ?? "",
            font: template.look.font ?? "",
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
      return { template: null, url: null, error: null, busy: false };
    });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Bill templates")}
        sub={t("Saved looks for bills. A bill keeps its template once it leaves draft.")}
        back={{ to: "/bill-design", label: t("Bill design") }}
        actions={<LinkButton to="/bill-design/templates/new" variant="primary">{t("New template")}</LinkButton>}
      />
      <ErrorBox error={q.error} retry={() => void q.refetch()} />
      {q.isPending && <Loading />}
      {q.data && q.data.templates.length === 0 && (
        <Card>
          <Stack>
            <h2>{t("No bill templates yet")}</h2>
            <p className="muted">{t("Make a template to keep a look that you can pick for a legal entity or as the default for all bills.")}</p>
            <div>
              <LinkButton to="/bill-design/templates/new" variant="primary">{t("New template")}</LinkButton>
            </div>
          </Stack>
        </Card>
      )}
      {q.data && q.data.templates.length > 0 && (
        <Grid min={18}>
          {q.data.templates.map((template) => (
            <Card
              key={template.id}
              title={template.name}
              actions={
                <>
                  <LinkButton to={`/bill-design/templates/${template.id}`} small>{t("Edit")}</LinkButton>
                  <Button small onClick={() => void duplicate(template)}>{t("Duplicate")}</Button>
                </>
              }
            >
              <Stack gap="small">
                {template.description && <p data-raw="">{template.description}</p>}
                <div className="row">
                  <Badge tone={template.source === "uploaded" ? "info" : "neutral"}>
                    {template.source === "uploaded" ? t("Uploaded") : t("Custom")}
                  </Badge>
                  <span className="muted">{t("Version {n}", { n: template.version_number })}</span>
                </div>
                <p className="muted">
                  {t("Look")}: <span data-raw="">{template.look.preset ?? t("Same as the office")}</span>
                  {template.look.accent && <> · <span data-raw="">{template.look.accent}</span></>}
                </p>
                <p className="muted">
                  {t("Used by")}:{" "}
                  {template.used_by.length ? (
                    <span data-raw="">{template.used_by.join(", ")}</span>
                  ) : (
                    t("Not used")
                  )}
                </p>
                <p className="muted">{t("Updated")}: <DateText value={template.updated_at} /></p>
                <div className="row">
                  {sees.prices && <Button small onClick={() => void showPreview(template)}>{t("Preview PDF")}</Button>}
                  <a className="btn small" href={`/api/v1/invoice-look-templates/${template.id}/download`}>{t("Download")}</a>
                </div>
              </Stack>
            </Card>
          ))}
        </Grid>
      )}
      <Card>
        <p className="muted">
          {t("Which template a bill prints with is set as the default on the Bill design page, or on a legal entity.")}
        </p>
      </Card>
      <Dialog
        open={preview.template !== null}
        wide
        title={t("PDF preview")}
        onClose={closePreview}
        actions={<Button onClick={closePreview}>{t("Close preview")}</Button>}
      >
        <Stack>
          <p>{t("Preview of")}: <span data-raw="">{preview.template?.name ?? ""}</span></p>
          <ErrorBox error={preview.error} retry={() => preview.template && void showPreview(preview.template)} />
          {preview.busy && <Loading />}
          {preview.url && !preview.busy && <PdfFrame url={preview.url} title={t("Bill preview")} height="28rem" />}
        </Stack>
      </Dialog>
    </Stack>
  );
}
