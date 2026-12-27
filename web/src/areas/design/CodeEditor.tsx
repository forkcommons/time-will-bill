// HTML and CSS templates for administrators: the old code editor, upload, built-in copy and previews.
// Closed by default; the office opens it on the Bill design page.
import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSees,
  api,
  ApiError,
  Button,
  Card,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  toFormData,
  useToast,
  type Values,
} from "../../kit";
import { PdfFrame, postPdf } from "./parts.tsx";
import type {
  HtmlHelp,
  HtmlPreviewReply,
  LookTemplate,
  LookTemplateList,
  LookTemplateReply,
} from "./types/index.ts";

function problem(e: unknown): { line?: number; hint?: string } {
  if (!(e instanceof ApiError)) return {};
  const data = (e.data ?? {}) as { line?: number; hint?: string };
  return { line: typeof data.line === "number" ? data.line : undefined, hint: typeof data.hint === "string" ? data.hint : undefined };
}

export default function CodeEditor() {
  const sees = useSees();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useQuery({ queryKey: ["settings", "bill_design"], queryFn: () => api.get<Values>("/api/v1/settings/bill_design") });
  const open = settings.data?.bill_design_code_editor === true;
  const help = useQuery({ queryKey: ["design", "html-help"], queryFn: () => api.get<HtmlHelp>("/api/v1/invoice-look-templates/html-help"), enabled: open });
  const list = useQuery({ queryKey: ["design", "templates"], queryFn: () => api.get<LookTemplateList>("/api/v1/invoice-look-templates"), enabled: open });
  const [selected, setSelected] = useState<LookTemplate | null>(null);
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [html, setHtml] = useState("");
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const [previewHtml, setPreviewHtml] = useState<string | null>(null);
  const [pdfUrl, setPdfUrl] = useState<string | null>(null);
  const area = useRef<HTMLTextAreaElement>(null);

  useEffect(() => () => {
    if (pdfUrl) URL.revokeObjectURL(pdfUrl);
  }, [pdfUrl]);

  const choose = (template: LookTemplate) => {
    setSelected(template);
    setName(template.name);
    setDescription(template.description ?? "");
    setHtml(template.html);
    setError(null);
    setPreviewHtml(null);
    setPdfUrl((old) => {
      if (old) URL.revokeObjectURL(old);
      return null;
    });
  };

  if (settings.isPending) return <Loading />;
  if (settings.error || !settings.data) return <ErrorBox error={settings.error} retry={() => void settings.refetch()} />;

  if (!open) {
    return (
      <Stack gap="large">
        <PageHead
          title={t("HTML and CSS templates")}
          sub={t("This page is for administrators who made a bill template in HTML and CSS in the old program.")}
          back={{ to: "/bill-design", label: t("Bill design") }}
        />
        <Card>
          <Stack>
            <p>{t("It is closed. An administrator can open it on the Bill design page when it is needed.")}</p>
            <div>
              <LinkButton to="/bill-design">{t("Bill design")}</LinkButton>
            </div>
          </Stack>
        </Card>
      </Stack>
    );
  }

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["design", "templates"] });
  };

  const upload = async (values: Values) => {
    setError(null);
    try {
      const reply = await api.post<LookTemplateReply>("/api/v1/invoice-look-templates/upload", toFormData(values));
      await refresh();
      choose(reply.template);
      toast(t("Template uploaded"));
    } catch (e) {
      setError(e);
    }
  };

  const copyBuiltin = async (builtin: string) => {
    setError(null);
    try {
      const reply = await api.post<LookTemplateReply>(`/api/v1/invoice-look-templates/builtin/${encodeURIComponent(builtin)}/duplicate`, {});
      await refresh();
      choose(reply.template);
      toast(t("Template copied"));
    } catch (e) {
      setError(e);
    }
  };

  const insert = (snippet: string) => {
    const box = area.current;
    if (!box) {
      setHtml((old) => old + snippet);
      return;
    }
    const start = box.selectionStart ?? html.length;
    const end = box.selectionEnd ?? html.length;
    const next = html.slice(0, start) + snippet + html.slice(end);
    setHtml(next);
    queueMicrotask(() => {
      box.focus();
      box.setSelectionRange(start + snippet.length, start + snippet.length);
    });
  };

  const goToLine = (line: number) => {
    const box = area.current;
    if (!box) return;
    const lines = html.split("\n");
    let at = 0;
    for (let i = 0; i < Math.min(line - 1, lines.length); i++) at += lines[i].length + 1;
    box.focus();
    box.setSelectionRange(at, at + (lines[line - 1]?.length ?? 0));
    box.scrollTop = Math.max(0, (line - 3) * 20);
  };

  const preview = async () => {
    setBusy(true);
    setError(null);
    try {
      const reply = await api.post<HtmlPreviewReply>("/api/v1/invoice-look-templates/preview-html", { html });
      setPreviewHtml(reply.html);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const previewPdf = async () => {
    setBusy(true);
    setError(null);
    try {
      const blob = await postPdf("/api/v1/invoice-look-templates/preview-pdf", { html, size: "A4" });
      setPdfUrl((old) => {
        if (old) URL.revokeObjectURL(old);
        return URL.createObjectURL(blob);
      });
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const save = async () => {
    if (!selected) return;
    setBusy(true);
    setError(null);
    try {
      const reply = await api.put<LookTemplateReply>(`/api/v1/invoice-look-templates/${selected.id}`, { name, description, html });
      await refresh();
      setSelected(reply.template);
      toast(t("Template saved"));
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const bad = problem(error);
  const errorLine = error instanceof ApiError ? error.message : "";

  return (
    <Stack gap="large">
      <PageHead
        title={t("HTML and CSS templates")}
        sub={t("This page is for administrators who made a bill template in HTML and CSS in the old program.")}
        back={{ to: "/bill-design", label: t("Bill design") }}
        actions={<LinkButton to="/bill-design/templates">{t("Bill templates")}</LinkButton>}
      />
      <div className="grid" style={{ "--min": "20rem" } as React.CSSProperties}>
        <Stack gap="large">
          <Card title={t("Upload a template")}>
            <Form
              fields={[{ name: "file", label: t("Template file"), type: "file", required: true, accept: ".html,.htm,text/html", help: t("An .html file with its own CSS. It is checked before it is saved.") }]}
              values={{}}
              submitLabel={t("Upload .html")}
              onCancel={() => undefined}
              onSubmit={upload}
            />
          </Card>
          <Card title={t("Built-in templates")}>
            <Stack>
              {(help.data?.builtin ?? []).map((b) => (
                <div key={b.name} className="row">
                  <div>
                    <strong data-raw="">{b.name}</strong>
                    <p className="muted" data-raw="">{b.description}</p>
                  </div>
                  <a className="btn small" href={`/api/v1/invoice-look-templates/builtin/${encodeURIComponent(b.name)}/download`}>{t("Download")}</a>
                  <Button onClick={() => void copyBuiltin(b.name)}>{t("Copy built-in template")}</Button>
                </div>
              ))}
            </Stack>
          </Card>
          <Card title={t("Saved templates")}>
            <Stack>
              {(list.data?.templates ?? []).map((template) => (
                <div key={template.id} className="row">
                  <div>
                    <strong data-raw="">{template.name}</strong>
                    <p className="muted">{template.html.trim() ? t("Has HTML and CSS") : t("Look only")}</p>
                  </div>
                  <div className="row">
                    <Button onClick={() => choose(template)}>{t("Edit code")}</Button>
                    <a className="btn small" href={`/api/v1/invoice-look-templates/${template.id}/download`}>{t("Download")}</a>
                  </div>
                </div>
              ))}
            </Stack>
          </Card>
        </Stack>
        <Stack gap="large">
          {selected ? (
            <Card title={t("Edit template")}>
              <Stack>
                <div className="field">
                  <label htmlFor="tpl-name">{t("Name")}</label>
                  <input id="tpl-name" type="text" maxLength={120} value={name} onChange={(e) => setName(e.target.value)} />
                </div>
                <div className="field">
                  <label htmlFor="tpl-description">{t("Description")}</label>
                  <input id="tpl-description" type="text" maxLength={255} value={description} onChange={(e) => setDescription(e.target.value)} />
                </div>
                <div className="field">
                  <label htmlFor="tpl-html">{t("Template HTML and CSS")}</label>
                  <textarea
                    id="tpl-html"
                    ref={area}
                    rows={18}
                    spellCheck={false}
                    style={{ fontFamily: "monospace", fontSize: "0.85rem" }}
                    value={html}
                    onChange={(e) => setHtml(e.target.value)}
                  />
                </div>
                <div>
                  <h3>{t("Variables")}</h3>
                  <p className="muted">{t("Click a name to put it where the cursor is.")}</p>
                  <div className="row wrap">
                    {(help.data?.variables ?? []).map((v) => (
                      <Button key={v.code} small title={v.hint} onClick={() => insert(v.code === "rows" ? "{% for row in rows %}\n  {{ row.description }} {{ money(row.total) }}\n{% endfor %}" : `{{ ${v.code} }}`)}>
                        <span data-raw="">{v.code}</span>
                      </Button>
                    ))}
                  </div>
                </div>
                <details>
                  <summary>{t("Fonts you can use ({n})", { n: help.data?.fonts.length ?? 0 })}</summary>
                  <p className="muted">{t("In CSS:")} <code data-raw="">{`@font-face { src: url("fonts/<file>") }`}</code></p>
                  <ul>
                    {(help.data?.fonts ?? []).map((f) => (
                      <li key={f}><code data-raw="">{`fonts/${f}`}</code></li>
                    ))}
                  </ul>
                </details>
                <div className="row wrap">
                  <Button variant="primary" disabled={busy} onClick={() => void save()}>{t("Save")}</Button>
                  {sees.prices && <Button disabled={busy} onClick={() => void preview()}>{t("Preview HTML")}</Button>}
                  {sees.prices && <Button disabled={busy} onClick={() => void previewPdf()}>{t("Preview PDF")}</Button>}
                  <a className="btn small" href={`/api/v1/invoice-look-templates/${selected.id}/download`}>{t("Download")}</a>
                </div>
              </Stack>
            </Card>
          ) : (
            <Card>
              <p className="muted">{t("Choose a template below to change its HTML and CSS, or upload one.")}</p>
            </Card>
          )}
          <ErrorBox error={error} />
          {error !== null && (
            <Card title={t("Template not saved")}>
              <Stack>
                {errorLine && <p>{errorLine}</p>}
                {bad.line !== undefined && <p>{t("Line {n}", { n: bad.line })}</p>}
                {bad.hint && (
                  <p>
                    {t("Did you mean")} <code data-raw="">{bad.hint}</code>?
                  </p>
                )}
                {bad.line !== undefined && <Button onClick={() => goToLine(bad.line ?? 1)}>{t("Go to line {n}", { n: bad.line })}</Button>}
              </Stack>
            </Card>
          )}
          {previewHtml && (
            <Card title={t("HTML preview")}>
              <iframe title={t("Template preview")} sandbox="allow-same-origin" srcDoc={previewHtml} style={{ width: "100%", height: "28rem", background: "#fff", border: 0 }} />
            </Card>
          )}
          {pdfUrl && (
            <Card title={t("PDF preview")}>
              <PdfFrame url={pdfUrl} title={t("Bill preview")} height="28rem" />
            </Card>
          )}
        </Stack>
      </div>
    </Stack>
  );
}
