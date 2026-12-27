import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, ApiError, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { cssProblems, type CssProblem } from "./brand.ts";
import { PortalNav } from "./parts.tsx";
import type { CustomizationAdmin } from "./types/index.ts";

function problemText(problem: CssProblem): string {
  switch (problem.code) {
    case "escape":
      return t("Line {line}: a backslash is not allowed in the custom style.", { line: problem.line });
    case "comment":
      return t("Line {line}: a comment is started and not closed.", { line: problem.line });
    case "string":
      return t("Line {line}: text in quotes is not closed on its line.", { line: problem.line });
    case "brace-open":
      return t("Line {line}: a block is opened and not closed.", { line: problem.line });
    case "brace-close":
      return t("Line {line}: a closing brace is there with no block to close.", { line: problem.line });
    case "at-rule":
      return t("Line {line}: {part} is not allowed. Only @media, @font-face and @keyframes may be used.", {
        line: problem.line,
        part: problem.part ?? "",
      });
    case "at-rule-dropped":
      return t("Line {line}: {part} is not allowed and is removed.", { line: problem.line, part: problem.part ?? "" });
    case "position":
      return t("Line {line}: the position value \"{part}\" could cover the whole screen and is not allowed.", {
        line: problem.line,
        part: problem.part ?? "",
      });
    case "picture":
      return t("Line {line}: {part} could load a picture from another place and is not allowed.", {
        line: problem.line,
        part: problem.part ?? "",
      });
    case "address":
      return t("Line {line}: a picture or font address from another place is not allowed. Only files on this program may be used.", {
        line: problem.line,
      });
  }
}

export default function PortalCustomization() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const base = `/api/v1/clients/${encodeURIComponent(id)}/portal-customization`;
  const query = useQuery({ queryKey: ["portal", "customization", id], queryFn: () => api.get<CustomizationAdmin>(base) });
  const [cssText, setCssText] = useState<string | null>(null);
  const save = async (values: Values) => {
    const problems = cssProblems(String(values.custom_css ?? ""));
    if (problems.length) {
      throw new ApiError(422, t("The custom style cannot be saved as it is."), "", {
        custom_css: problemText(problems[0]!),
      });
    }
    const logo = values.logo as File[] | File | undefined;
    const file = Array.isArray(logo) ? logo[0] : logo;
    if (file instanceof File) {
      const form = new FormData();
      form.append("logo", file);
      await api.post(`${base}/logo`, form);
    }
    const body: Record<string, unknown> = {
      logo_url: values.logo_url || null,
      portal_title: values.portal_title || null,
      portal_description: values.portal_description || null,
      welcome_message: values.welcome_message || null,
      primary_color: values.primary_color || null,
      secondary_color: values.secondary_color || null,
      accent_color: values.accent_color || null,
      font_family: values.font_family || null,
      heading_font: values.heading_font || null,
      custom_css: values.custom_css || null,
      custom_header_html: values.custom_header_html || null,
      custom_footer_html: values.custom_footer_html || null,
      show_projects: Boolean(values.show_projects),
      show_invoices: Boolean(values.show_invoices),
      show_time_entries: Boolean(values.show_time_entries),
      show_quotes: Boolean(values.show_quotes),
    };
    await api.put(base, body);
    setCssText(null);
    await client.invalidateQueries({ queryKey: ["portal", "customization", id] });
    await query.refetch();
    toast(t("Portal customization updated successfully"));
  };
  if (query.isError) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) {
    return (
      <Stack gap="large">
        <PortalNav />
        <PageHead title={t("Portal Customization")} />
        <Loading />
      </Stack>
    );
  }
  const { client: info, customization } = query.data;
  const cssValue = cssText ?? customization.custom_css ?? "";
  const problems = cssProblems(cssValue);
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={t("Portal Customization")}
        sub={<span data-raw="">{info.name}</span>}
        back={{ to: `/clients/${info.id}`, label: t("Client") }}
      />
      {problems.length > 0 && (
        <Card title={t("The custom style is not used as it is")}>
          <div role="alert">
            <p>{t("The client page does not use the custom style while these parts are there, because they could cover the page or load something from another place.")}</p>
            <ul>
              {problems.map((problem, index) => (
                <li key={index}>{problemText(problem)}</li>
              ))}
            </ul>
          </div>
        </Card>
      )}
      <Card>
        <Form
          onChange={(next) => setCssText(String(next.custom_css ?? ""))}
          fields={[
            { name: "logo_url", label: t("Logo URL"), type: "text", maxLength: 500 },
            { name: "logo", label: t("Upload Logo"), type: "file", accept: "image/png,image/jpeg,image/gif,image/svg+xml,image/webp", current: customization.logo_upload_path ?? undefined },
            { name: "portal_title", label: t("Portal Title"), type: "text", maxLength: 200 },
            { name: "portal_description", label: t("Portal Description"), type: "textarea" },
            { name: "welcome_message", label: t("Welcome Message"), type: "textarea" },
            { name: "primary_color", label: t("Primary Color"), type: "color" },
            { name: "secondary_color", label: t("Secondary Color"), type: "color" },
            { name: "accent_color", label: t("Accent Color"), type: "color" },
            { name: "font_family", label: t("Font Family"), type: "text", maxLength: 100 },
            { name: "heading_font", label: t("Heading Font"), type: "text", maxLength: 100 },
            { name: "show_projects", label: t("Show Projects"), type: "switch" },
            { name: "show_invoices", label: t("Show Invoices"), type: "switch" },
            { name: "show_time_entries", label: t("Show Time Entries"), type: "switch" },
            { name: "show_quotes", label: t("Show Quotes"), type: "switch" },
            {
              name: "custom_css",
              label: t("Custom CSS"),
              type: "textarea",
              help: t("Simple style rules for the client page. @media, @font-face with local files and @keyframes are allowed; links to other places are not."),
            },
            { name: "custom_header_html", label: t("Custom Header HTML"), type: "textarea" },
            { name: "custom_footer_html", label: t("Custom Footer HTML"), type: "textarea" },
          ]}
          values={{
            logo_url: customization.logo_url ?? "",
            logo: [],
            portal_title: customization.portal_title ?? "",
            portal_description: customization.portal_description ?? "",
            welcome_message: customization.welcome_message ?? "",
            primary_color: customization.primary_color ?? "",
            secondary_color: customization.secondary_color ?? "",
            accent_color: customization.accent_color ?? "",
            font_family: customization.font_family ?? "",
            heading_font: customization.heading_font ?? "",
            show_projects: customization.show_projects,
            show_invoices: customization.show_invoices,
            show_time_entries: customization.show_time_entries,
            show_quotes: customization.show_quotes,
            custom_css: customization.custom_css ?? "",
            custom_header_html: customization.custom_header_html ?? "",
            custom_footer_html: customization.custom_footer_html ?? "",
          }}
          submitLabel={t("Save Customization")}
          onSubmit={save}
        />
      </Card>
    </Stack>
  );
}
