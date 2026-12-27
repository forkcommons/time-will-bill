// Choose the look of the bill: preset, colours, font, texts, logo and the default template.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSees,
  api,
  Button,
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
import { LogoCard, PdfFrame, postPdf } from "./parts.tsx";
import type { LookTemplateList } from "./types/index.ts";

function fields(templates: LookTemplateList | undefined): Field[] {
  const templateOptions = [
    { value: "visual", label: t("Visual layout (the designer)") },
    { value: "builtin:simple", label: t("Simple (built-in)") },
    ...(templates?.templates ?? []).map((tpl) => ({ value: tpl.reference, label: tpl.name })),
  ];
  return [
    {
      name: "invoice_look_preset",
      label: t("Look"),
      type: "choice",
      required: true,
      options: [
        { value: "classic", label: t("Classic") },
        { value: "modern", label: t("Modern") },
        { value: "minimal", label: t("Minimal") },
        { value: "warm", label: t("Warm") },
      ],
    },
    {
      name: "invoice_look_accent",
      label: t("Accent colour"),
      type: "text",
      placeholder: "#1b4d89",
      help: t("Six hex digits, like #1b4d89. Leave empty for the colour of the look."),
    },
    {
      name: "invoice_look_font",
      label: t("Letters"),
      type: "choice",
      options: [
        { value: "", label: t("Same as the look") },
        { value: "sans", label: t("Sans serif") },
        { value: "serif", label: t("Serif") },
      ],
    },
    {
      name: "invoice_pdf_template",
      label: t("Default bill template"),
      type: "choice",
      required: true,
      options: templateOptions,
      help: t("A legal entity may pick another template. A bill keeps its template once it leaves draft."),
    },
    {
      name: "invoice_notes",
      label: t("Notes on bills"),
      type: "textarea",
      help: t("Printed in the notes box and used when a bill has no notes of its own."),
    },
    {
      name: "invoice_terms",
      label: t("Payment terms on bills"),
      type: "textarea",
      help: t("Used when a bill has no terms of its own."),
    },
    {
      name: "pdf_credit_line",
      label: t("Small line at the foot of PDFs"),
      type: "switch",
      help: t("Prints the small line of the program at the bottom of exported PDFs."),
    },
    {
      name: "bill_design_code_editor",
      label: t("HTML template editor for administrators"),
      type: "switch",
      help: t("This page is for administrators who made a bill template in HTML and CSS in the old program. Keep it closed for normal use."),
    },
  ];
}

export default function Look() {
  const sees = useSees();
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({ queryKey: ["settings", "bill_design"], queryFn: () => api.get<Values>("/api/v1/settings/bill_design") });
  const templates = useQuery({ queryKey: ["design", "templates"], queryFn: () => api.get<LookTemplateList>("/api/v1/invoice-look-templates") });
  const [draft, setDraft] = useState<Values>({});
  const [url, setUrl] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);

  useEffect(() => () => {
    if (url) URL.revokeObjectURL(url);
  }, [url]);

  if (q.isPending) return <Loading />;
  if (q.error || !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;

  const previewValues = { ...q.data, ...draft };
  const preview = async () => {
    setBusy(true);
    setError(null);
    try {
      const blob = await postPdf("/api/v1/bill-design/preview", {
        preset: String(previewValues.invoice_look_preset ?? "modern"),
        accent: String(previewValues.invoice_look_accent ?? ""),
        font: String(previewValues.invoice_look_font ?? ""),
        size: "A4",
      });
      setUrl((old) => {
        if (old) URL.revokeObjectURL(old);
        return URL.createObjectURL(blob);
      });
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Bill design")}
        sub={t("Choose how bills look: the look, colours, letters, texts and logo. Or place every field yourself in the designer.")}
        actions={
          <>
            <LinkButton to="/bill-design/templates">{t("Templates")}</LinkButton>
            <LinkButton to="/bill-design/designer" variant="primary">{t("Open designer")}</LinkButton>
          </>
        }
      />
      <div className="grid" style={{ "--min": "20rem" } as React.CSSProperties}>
        <Card title={t("Look of the bill")}>
          <Form
            fields={fields(templates.data)}
            values={q.data}
            onChange={setDraft}
            onSubmit={async (next) => {
              await api.put("/api/v1/settings/bill_design", next);
              await Promise.all([
                client.invalidateQueries({ queryKey: ["settings", "bill_design"] }),
                client.invalidateQueries({ queryKey: ["settings", "office"] }),
                client.invalidateQueries({ queryKey: ["design", "templates"] }),
                client.invalidateQueries({ queryKey: ["me"] }),
              ]);
              toast(t("Saved"));
            }}
          >
            <div className="row">
              {sees.prices && <Button disabled={busy} onClick={() => void preview()}>{t("Preview PDF")}</Button>}
            </div>
          </Form>
        </Card>
        <Stack gap="large">
          <Card title={t("Preview")}>
            <Stack>
              <ErrorBox error={error} retry={() => void preview()} />
              {url ? (
                <PdfFrame url={url} title={t("Bill preview")} />
              ) : (
                <p className="muted">{t("Press Preview PDF to see the bill with these choices, on the newest bill or a sample bill.")}</p>
              )}
            </Stack>
          </Card>
          <LogoCard />
        </Stack>
      </div>
    </Stack>
  );
}
