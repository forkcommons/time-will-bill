import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  ApiError,
  Card,
  ErrorBox,
  Form,
  Grid,
  Loading,
  PageHead,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { legalEntitiesApi, VAT_CATEGORIES } from "./parts.tsx";
import type { EntityInput, EntityRecord, TemplateOptions } from "./types/index.ts";

function createFields(templates: TemplateOptions): Field[] {
  return [
    { name: "short_name", label: t("Short name, in lists"), type: "text", required: true, maxLength: 200 },
    { name: "legal_name", label: t("Legal name, on invoices"), type: "text", maxLength: 255 },
    { name: "registration_number", label: t("Identification number"), type: "text", maxLength: 100 },
    { name: "vat_number", label: t("VAT no."), type: "text", maxLength: 100, placeholder: t("if registered") },
    { name: "country", label: t("Country code"), type: "text", maxLength: 2, help: t("Two letters, ISO 3166") },
    { name: "address", label: t("Legal address"), type: "textarea" },
    { name: "email", label: t("E-mail"), type: "text", maxLength: 200 },
    { name: "phone", label: t("Phone"), type: "text", maxLength: 50 },
    { name: "website", label: t("Website"), type: "text", maxLength: 200 },
    {
      name: "logo",
      label: t("Logo"),
      type: "file",
      accept: "image/png,image/jpeg,image/gif,image/webp",
      help: t("Printed on invoices from this entity. PNG, JPG, GIF or WebP."),
    },
    {
      name: "pdf_template",
      label: t("Invoice template"),
      type: "choice",
      placeholder: t("Default ({name})", { name: templates.default_label }),
      options: templates.choices.map((c) => ({ value: c.ref, label: c.label })),
    },
    {
      name: "number_format",
      label: t("Number format"),
      type: "text",
      placeholder: t("INV-{YYYY}-{SEQ}", { YYYY: "{YYYY}", SEQ: "{SEQ}" }),
      help: t(
        "It becomes the default series of the entity; series for clients are added on its page. Empty: the series from Settings.",
      ),
    },
    {
      name: "default_vat_category",
      label: t("VAT category"),
      type: "choice",
      placeholder: t("Default from settings"),
      options: VAT_CATEGORIES.map((c) => ({ value: c, label: c })),
    },
    { name: "default_tax_rate", label: t("Tax rate, %"), type: "number" },
    { name: "default_vat_exemption_code", label: t("VAT exemption code"), type: "text", maxLength: 50 },
    { name: "default_vat_exemption_reason", label: t("VAT exemption reason"), type: "text" },
    { name: "default_terms", label: t("Terms, at the bottom of the invoice"), type: "textarea" },
  ];
}

export default function NewEntity() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [error, setError] = useState<unknown>(null);
  const templates = useQuery({
    queryKey: ["entities", "templates"],
    queryFn: () => api.get<TemplateOptions>(`${legalEntitiesApi}/templates`),
  });
  if (templates.error) return <ErrorBox error={templates.error} retry={() => void templates.refetch()} />;
  if (!templates.data) return <Loading />;

  const create = async (values: Values) => {
    setError(null);
    const tax = values.default_tax_rate;
    const input: EntityInput = {
      short_name: String(values.short_name ?? ""),
      legal_name: String(values.legal_name ?? ""),
      country: String(values.country ?? ""),
      registration_number: String(values.registration_number ?? ""),
      vat_number: String(values.vat_number ?? ""),
      address: String(values.address ?? ""),
      email: String(values.email ?? ""),
      phone: String(values.phone ?? ""),
      website: String(values.website ?? ""),
      pdf_template: values.pdf_template ? String(values.pdf_template) : null,
      number_format: String(values.number_format ?? ""),
      default_vat_category: String(values.default_vat_category ?? ""),
      default_tax_rate: tax === "" || tax == null ? null : String(tax),
      default_vat_exemption_code: String(values.default_vat_exemption_code ?? ""),
      default_vat_exemption_reason: String(values.default_vat_exemption_reason ?? ""),
      default_terms: String(values.default_terms ?? ""),
    };
    try {
      const reply = await api.post<EntityRecord>(legalEntitiesApi, input);
      const id = reply.billing_entity.id;
      const logo = Array.isArray(values.logo) ? (values.logo[0] as File | undefined) : undefined;
      if (logo) {
        const form = new FormData();
        form.append("logo", logo);
        try {
          await api.post(`${legalEntitiesApi}/${id}/logo`, form);
        } catch (e) {
          toast(e instanceof ApiError ? e.message : t("The logo was not saved."), { tone: "bad" });
        }
      }
      await client.invalidateQueries({ queryKey: ["entities"] });
      toast(t("Legal entity created"));
      await navigate(`/legal-entities/${id}/accounts/new?created=1`);
    } catch (e) {
      setError(e);
      throw e;
    }
  };

  return (
    <>
      <PageHead
        title={t("Add legal entity")}
        sub={t("A company or an individual entrepreneur that issues invoices.")}
        back={{ to: "/legal-entities", label: t("Back to legal entities") }}
      />
      <ErrorBox error={error} />
      <Grid min={20}>
        <Card>
          <Form
            fields={createFields(templates.data)}
            submitLabel={t("Create entity")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/legal-entities")}
            onSubmit={create}
          />
        </Card>
        <Card title={t("Help")}>
          <p>
            <strong>{t("Short name")}</strong> {t("is what you pick in the invoice form.")}{" "}
            <strong>{t("Legal name")}</strong> {t("is printed on the invoice.")}
          </p>
          <p>
            <strong>{t("Payment accounts")}</strong> {t("are added right after the entity is created.")}
          </p>
          <p>{t("An entity can be deleted until it is used on an invoice. After that, archive it.")}</p>
        </Card>
      </Grid>
    </>
  );
}
