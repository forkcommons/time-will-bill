import { useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "react-router";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { groupIban, legalEntitiesApi, NumberingHelp, NumberingProblems, StatusBadge, VAT_CATEGORIES } from "./parts.tsx";
import type { EntityInput, EntityRecord, NumberingContext, NumberingInput } from "./types/index.ts";

function baseValues(record: EntityRecord): Values {
  const e = record.billing_entity;
  const numbering = record.numbering;
  const values: Values = {
    short_name: e.short_name,
    legal_name: e.legal_name,
    registration_number: e.registration_number ?? "",
    vat_number: e.vat_number ?? "",
    country: e.country ?? "",
    address: e.address ?? "",
    email: e.email ?? "",
    phone: e.phone ?? "",
    website: e.website ?? "",
    pdf_template: e.pdf_template ?? "",
    default_vat_category: e.default_vat_category ?? "",
    default_tax_rate: e.default_tax_rate != null ? String(e.default_tax_rate) : "",
    default_vat_exemption_code: e.default_vat_exemption_code ?? "",
    default_vat_exemption_reason: e.default_vat_exemption_reason ?? "",
    default_terms: e.default_terms ?? "",
    number_format: numbering.default ? numbering.default.series.number_format : numbering.legacy_format,
    printed_format: numbering.default ? numbering.default.series.printed_format : "{NUMBER}",
    reset_yearly: numbering.default ? numbering.default.series.reset_yearly : false,
    next_seq_0: String(numbering.plain_next),
  };
  for (const [year, next] of numbering.reset_years) values[`next_seq_${year}`] = String(next);
  if (e.logo_filename) values.remove_logo = false;
  return values;
}

function entityFields(record: EntityRecord): Field[] {
  const e = record.billing_entity;
  const fields: Field[] = [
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
      current: e.logo_filename ? `${legalEntitiesApi}/${e.id}/logo?v=${encodeURIComponent(e.logo_filename)}` : undefined,
      help: t("Printed on invoices from this entity. PNG, JPG, GIF or WebP."),
    },
  ];
  if (e.logo_filename) fields.push({ name: "remove_logo", label: t("Remove the current logo"), type: "switch" });
  fields.push(
    {
      name: "pdf_template",
      label: t("Invoice template"),
      type: "choice",
      placeholder: t("Default ({name})", { name: record.templates.default_label }),
      options: record.templates.choices.map((c) => ({ value: c.ref, label: c.label })),
      help: t("Follows the default for all entities. Pick a template only if this entity needs its own."),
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
    {
      name: "number_format",
      label: t("Number format"),
      type: "text",
      placeholder: t("INV-{YYYY}-{SEQ}", { YYYY: "{YYYY}", SEQ: "{SEQ}" }),
    },
    { name: "printed_format", label: t("Printed as"), type: "text" },
    {
      name: "reset_yearly",
      label: t("Restart every year"),
      type: "switch",
      help: t("Next {SEQ} starts again at 1 every year. The year is the issue date's, for the counter and for {YYYY}; {MM} is not allowed."),
    },
    {
      name: "next_seq_0",
      label: t("Next {SEQ}"),
      type: "number",
      help: t("To continue a numbering started elsewhere, put the next number here."),
      showIf: (values) => !values.reset_yearly,
    },
  );
  for (const [year] of record.numbering.reset_years) {
    fields.push({
      name: `next_seq_${year}`,
      label: t("Next {SEQ} in {year}", { year: String(year) }),
      type: "number",
      help: t("One counter per year: an invoice takes the counter of its issue date's year. The years follow today's date: this year and the next (in January also the last one)."),
      showIf: (values) => Boolean(values.reset_yearly),
    });
  }
  return fields;
}

function numberingInput(values: Values, numbering: NumberingContext): NumberingInput {
  const reset = Boolean(values.reset_yearly);
  const next_seqs: Record<string, string | number | null> = {};
  if (reset) {
    for (const [year] of numbering.reset_years) {
      const value = values[`next_seq_${year}`];
      next_seqs[String(year)] = value === "" || value == null ? null : String(value);
    }
  } else {
    const value = values.next_seq_0;
    next_seqs["0"] = value === "" || value == null ? null : String(value);
  }
  return {
    posted: true,
    number_format: String(values.number_format ?? ""),
    printed_format: String(values.printed_format ?? ""),
    reset_yearly: reset,
    next_seqs,
  };
}

function entityInput(values: Values, numbering: NumberingContext): EntityInput {
  const tax = values.default_tax_rate;
  return {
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
    default_vat_category: String(values.default_vat_category ?? ""),
    default_tax_rate: tax === "" || tax == null ? null : String(tax),
    default_vat_exemption_code: String(values.default_vat_exemption_code ?? ""),
    default_vat_exemption_reason: String(values.default_vat_exemption_reason ?? ""),
    default_terms: String(values.default_terms ?? ""),
    numbering: numberingInput(values, numbering),
  };
}

export default function EntityPage() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const [version, setVersion] = useState(0);
  const [override, setOverride] = useState<Values>({});
  const [live, setLive] = useState<Values>({});
  const [formError, setFormError] = useState<ApiError | null>(null);
  const [warnings, setWarnings] = useState<EntityRecord["warnings"]>([]);
  const query = useQuery({
    queryKey: ["entity", id],
    queryFn: () => api.get<EntityRecord>(`${legalEntitiesApi}/${id}`),
    enabled: id !== undefined,
  });
  const record = query.data;
  const base = useMemo(() => (record ? baseValues(record) : {}), [record]);
  const values = useMemo(() => ({ ...base, ...override }), [base, override]);
  if (!record) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const entity = record.billing_entity;
  const numbering = record.numbering;
  const fields = entityFields(record);
  const previewTemplate = String(live.pdf_template ?? base.pdf_template ?? "");
  const previewUrl = `${legalEntitiesApi}/${entity.id}/preview-pdf?template=${encodeURIComponent(previewTemplate || "default")}`;

  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["entities"] }),
      client.invalidateQueries({ queryKey: ["entity", id] }),
    ]);
  };

  const save = async (next: Values) => {
    setFormError(null);
    setWarnings([]);
    try {
      const logo = Array.isArray(next.logo) ? (next.logo[0] as File | undefined) : undefined;
      if (logo) {
        const form = new FormData();
        form.append("logo", logo);
        try {
          await api.post(`${legalEntitiesApi}/${entity.id}/logo`, form);
        } catch (e) {
          if (e instanceof ApiError) throw new ApiError(e.status, e.message, e.code, { logo: e.message }, e.data);
          throw e;
        }
      } else if (next.remove_logo) {
        await api.del(`${legalEntitiesApi}/${entity.id}/logo`);
      }
      const reply = await api.put<EntityRecord>(`${legalEntitiesApi}/${entity.id}`, entityInput(next, numbering));
      setWarnings(reply.warnings ?? []);
      await refresh();
      toast(t("Legal entity saved"));
      setOverride({});
      setLive({});
      setVersion((v) => v + 1);
    } catch (e) {
      if (e instanceof ApiError) setFormError(e);
      throw e;
    }
  };

  const archive = async () => {
    try {
      const reply = await api.post<{ billing_entity: { status: string } }>(`${legalEntitiesApi}/${entity.id}/archive`, {});
      await refresh();
      toast(reply.billing_entity.status === "archived" ? t("Legal entity archived") : t("Legal entity restored"));
    } catch (e) {
      toast(e instanceof ApiError ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const remove = async () => {
    await api.del(`${legalEntitiesApi}/${entity.id}`);
    await refresh();
    toast(t("Legal entity deleted"));
    await navigate("/legal-entities");
  };

  const actions = (
    <>
      <Button small onClick={() => window.open(previewUrl, "_blank", "noopener,noreferrer")}>
        {t("Preview invoice PDF")}
      </Button>
      <Button small onClick={() => void archive()}>
        {entity.status === "archived" ? t("Restore") : t("Archive")}
      </Button>
      <Button
        small
        variant="danger"
        disabled={record.is_used}
        title={record.is_used ? t("Used on invoices, archive it instead") : undefined}
        onClick={() => setAsking(true)}
      >
        {t("Delete")}
      </Button>
    </>
  );

  return (
    <Stack gap="large">
      <PageHead
        title={entity.short_name}
        raw
        sub={t("Who issues invoices: details, payment accounts, invoice defaults.")}
        back={{ to: "/legal-entities", label: t("Our legal entities") }}
        actions={actions}
      />
      {record.is_used && <p className="muted">{t("Used on invoices, archive it instead")}</p>}
      <NumberingProblems
        error={formError}
        warnings={warnings}
        onUse={(field, number) => {
          setOverride({ ...base, ...live, [field]: number });
          setFormError(null);
          setVersion((v) => v + 1);
        }}
      />
      <Card
        title={t("Payment accounts")}
        actions={
          <LinkButton to={`/legal-entities/${entity.id}/accounts/new`} small>
            {t("Add account")}
          </LinkButton>
        }
      >
        {record.accounts.length === 0 ? (
          <p className="muted">{t("No payment accounts yet. Invoices from this entity will have no payment details.")}</p>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Account")}</th>
                  <th scope="col">{t("IBAN")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col" className="end">{t("Open")}</th>
                </tr>
              </thead>
              <tbody>
                {record.accounts.map((account) => (
                  <tr key={account.id} className={account.is_active ? undefined : "muted"}>
                    <td data-label={t("Account")}>
                      <Data>{account.bank_name ? `${account.bank_name} · ${account.currency}` : account.currency}</Data>
                    </td>
                    <td data-label={t("IBAN")}>
                      <Data><code>{groupIban(account.iban)}</code></Data>
                    </td>
                    <td data-label={t("Status")}><StatusBadge status={account.status} /></td>
                    <td data-label={t("Open")} className="end">
                      <Link to={`/legal-entities/${entity.id}/accounts/${account.id}`}>{t("Open")}</Link>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <Card>
        <Form
          key={version}
          fields={fields}
          values={values}
          submitLabel={t("Save changes")}
          onChange={(next) => setLive(next)}
          onSubmit={save}
        />
      </Card>
      <Card
        id="numbering"
        title={t("Series by client")}
        actions={
          <LinkButton to={`/legal-entities/${entity.id}/series/new`} small>
            {t("Add series")}
          </LinkButton>
        }
      >
        {numbering.rows.length === 0 ? (
          <p className="muted">{t("No series for clients yet: all invoices take the default series.")}</p>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Client")}</th>
                  {numbering.client_entities_on && <th scope="col">{t("Bill to")}</th>}
                  <th scope="col">{t("Used for")}</th>
                  <th scope="col">{t("Format and printed as")}</th>
                  <th scope="col">{t("Next and last")}</th>
                  <th scope="col" className="end">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {numbering.rows.map((row) => (
                  <tr key={row.series.id} className={row.idle ? "muted" : undefined}>
                    <td data-label={t("Client")}>
                      <Data>{row.client}</Data>{" "}
                      {row.series.status !== "active" && <StatusBadge status={row.series.status} />}
                    </td>
                    {numbering.client_entities_on && (
                      <td data-label={t("Bill to")}>
                        {row.removed ? (
                          <Badge tone="bad">{t("legal entity removed")}</Badge>
                        ) : row.series.client_entity_id ? (
                          <Data>{row.bill_to}</Data>
                        ) : (
                          t("Any legal entity")
                        )}
                      </td>
                    )}
                    <td data-label={t("Used for")}><Data>{row.used_for}</Data></td>
                    <td data-label={t("Format and printed as")}>
                      <div><Data><code>{row.series.number_format}</code></Data></div>
                      <div>
                        {t("Printed as")}: <Data><code>{row.series.printed_format}</code></Data>
                      </div>
                    </td>
                    <td data-label={t("Next and last")}>
                      <div>{t("Next")}: <Num value={row.next} /></div>
                      <div>
                        {row.last ? (
                          <>
                            {t("Last")}: <Data>{row.last.number}</Data>
                            {row.last.printed && row.last.printed !== row.last.number && (
                              <span> · {t("printed {printed}", { printed: row.last.printed })}</span>
                            )}
                            {" · "}
                            <DateText value={row.last.date} />
                          </>
                        ) : (
                          t("None yet")
                        )}
                      </div>
                    </td>
                    <td data-label={t("Actions")} className="end">
                      <Link to={`/legal-entities/${entity.id}/series/${row.series.id}`}>{t("Edit")}</Link>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        {numbering.client_entities_on ? (
          <p className="muted">
            {t(
              "A client can have one series for each of its legal entities (the Bill to of the invoice) and one for any legal entity. An invoice takes the series for its Bill to; if there is none, the one for any legal entity.",
            )}
          </p>
        ) : (
          numbering.rows.some((row) => row.bill_to) && (
            <p className="muted">
              {t(
                "Client legal entities are switched off, so invoices do not name the client's legal entity and each client has one series in use. A series made for one legal entity of a client waits until the module is on again.",
              )}
            </p>
          )
        )}
      </Card>
      <Card title={t("Invoice numbering")}>
        {numbering.default ? (
          <p>
            {t("Next:")} <Data><code>{numbering.default.next.number}</code></Data>
            {numbering.default.next.printed !== numbering.default.next.number && (
              <> · {t("printed {printed}.", { printed: numbering.default.next.printed })}</>
            )}
          </p>
        ) : (
          <p className="muted">
            {t("No default series: invoices for clients with no series below get the number from Settings.")}
          </p>
        )}
        <NumberingHelp />
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete legal entity")}
        lost={t("The legal entity, its payment accounts and its invoice series are lost.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
