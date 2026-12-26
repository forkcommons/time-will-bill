import { useEffect, useMemo, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  ApiError,
  Button,
  Card,
  Data,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { legalEntitiesApi, NumberingProblems, statuses } from "./parts.tsx";
import type { SeriesFormData, SeriesInput, SeriesReply } from "./types/index.ts";

function formValues(data: SeriesFormData): Values {
  const s = data.series;
  return {
    client_id: s?.client_id != null ? String(s.client_id) : "",
    client_entity_id: s?.client_entity_id != null ? String(s.client_entity_id) : "",
    number_format: s?.number_format ?? "",
    printed_format: s?.printed_format ?? "{NUMBER}",
    next_seq_0: String(data.next_seq ?? 1),
    status: s?.status ?? "active",
  };
}

function seriesFields(data: SeriesFormData, current: Values): Field[] {
  const clientId = String(current.client_id ?? "");
  const choices = data.client_entities[clientId] ?? [];
  const fields: Field[] = [
    {
      name: "client_id",
      label: t("Client"),
      type: "choice",
      required: true,
      placeholder: t("Choose a client"),
      options: data.clients.map((c) => ({ value: String(c.id), label: c.name })),
    },
  ];
  if (data.client_entities_on) {
    fields.push({
      name: "client_entity_id",
      label: t("Bill to"),
      type: "choice",
      placeholder: t("Any legal entity of this client"),
      options: choices.map((e) => ({ value: String(e.id), label: e.legal_name })),
      help: t("Shown only when client legal entities are on. Off: the series is for the client."),
    });
  }
  fields.push(
    {
      name: "number_format",
      label: t("Number format"),
      type: "text",
      required: true,
      placeholder: t("CLIENT-{SEQ}", { SEQ: "{SEQ}" }),
      help: t("Stored on the invoice and unique across all invoices"),
    },
    {
      name: "printed_format",
      label: t("Printed as"),
      type: "text",
      help: t(
        "What the client sees on the PDF and in emails. E-invoices get the number. {NUMBER}: the whole number.",
      ),
    },
    {
      name: "next_seq_0",
      label: t("Next {SEQ}"),
      type: "number",
      required: true,
      help: t("To continue a numbering started elsewhere, put the next number here"),
    },
  );
  if (data.series) {
    fields.push({
      name: "status",
      label: t("Status"),
      type: "choice",
      required: true,
      options: statuses(),
      help: t("An archived series is not picked; its numbers stay on their invoices."),
    });
  }
  return fields;
}

function bodyOf(values: Values, editing: boolean): SeriesInput {
  const id = (key: string) => {
    const value = values[key];
    return value === "" || value == null ? null : Number(value);
  };
  const next = values.next_seq_0;
  return {
    client_id: id("client_id"),
    client_entity_id: id("client_entity_id"),
    number_format: String(values.number_format ?? ""),
    printed_format: String(values.printed_format ?? ""),
    status: editing ? String(values.status ?? "active") : "active",
    next_seq_0: next === "" || next == null ? null : Number(next),
  };
}

export default function SeriesPage() {
  const { id, series_id: seriesId } = useParams();
  const editing = seriesId !== undefined;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [version, setVersion] = useState(0);
  const [override, setOverride] = useState<Values>({});
  const [live, setLive] = useState<Values>({});
  const [formError, setFormError] = useState<ApiError | null>(null);
  const [lastField, setLastField] = useState<"number_format" | "printed_format">("number_format");
  useEffect(() => {
    const onFocus = (event: FocusEvent) => {
      const target = event.target as HTMLElement | null;
      const fieldId = target?.id ?? "";
      if (fieldId.includes("-number_format")) setLastField("number_format");
      else if (fieldId.includes("-printed_format")) setLastField("printed_format");
    };
    document.addEventListener("focusin", onFocus);
    return () => document.removeEventListener("focusin", onFocus);
  }, []);
  const query = useQuery({
    queryKey: ["series-form", id, seriesId ?? "new"],
    queryFn: () =>
      editing
        ? api.get<SeriesFormData>(`${legalEntitiesApi}/${id}/series/${seriesId}`)
        : api.get<SeriesFormData>(`${legalEntitiesApi}/${id}/series/choices`),
    enabled: id !== undefined,
  });
  const data = query.data;
  const base = useMemo(() => (data ? formValues(data) : {}), [data]);
  const current = useMemo(() => ({ ...base, ...override }), [base, override]);
  if (!data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const insertToken = (token: string) => {
    setOverride({ ...base, ...live, [lastField]: String(current[lastField] ?? "") + token });
    setVersion((v) => v + 1);
  };

  const entityUrl = `/legal-entities/${id}`;

  const save = async (values: Values) => {
    setFormError(null);
    try {
      const reply = editing
        ? await api.put<SeriesReply>(`${legalEntitiesApi}/${id}/series/${seriesId}`, bodyOf(values, true))
        : await api.post<SeriesReply>(`${legalEntitiesApi}/${id}/series`, bodyOf(values, false));
      await Promise.all([
        client.invalidateQueries({ queryKey: ["entities"] }),
        client.invalidateQueries({ queryKey: ["entity", id] }),
        client.invalidateQueries({ queryKey: ["series-form"] }),
      ]);
      toast(t("Series saved"));
      for (const warning of reply.warnings ?? []) toast(warning.message, { tone: "bad" });
      await navigate(`${entityUrl}#numbering`);
    } catch (e) {
      if (e instanceof ApiError) setFormError(e);
      throw e;
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit series") : t("Add series")}
        sub={
          <>
            <Data>{data.entity.short_name}</Data> · {t("Invoices to this client get their own numbers")}
          </>
        }
        back={{ to: `${entityUrl}#numbering`, label: t("Back to {entity}", { entity: data.entity.short_name }) }}
      />
      {data.kept_bill_to && (
        <Card>
          <p>
            <strong>{t("For the legal entity")}</strong> <Data>{data.kept_bill_to}</Data>
          </p>
          <p className="muted">
            {t(
              "This series was made for invoices billed to this legal entity of the client. Client legal entities are switched off, so no invoice takes it until the module is on again.",
            )}
          </p>
        </Card>
      )}
      {data.preview && (
        <Card title={t("Next invoice to {series}", { series: data.preview.series })}>
          <p>
            {t("Number")}: <Data><code>{data.preview.number}</code></Data>
          </p>
          <p>{t("On the PDF: {text}", { text: t("Invoice No. {number}", { number: data.preview.printed }) })}</p>
        </Card>
      )}
      <NumberingProblems
        error={formError}
        onUse={(field, number) => {
          setOverride({ ...base, ...live, [field]: number });
          setFormError(null);
          setVersion((v) => v + 1);
        }}
      />
      <Card>
        <Form
          key={version}
          fields={seriesFields(data, current)}
          values={current}
          submitLabel={t("Save series")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(entityUrl)}
          onChange={(next) => setLive(next)}
          onSubmit={save}
        >
          <Stack gap="small">
            <Row>
              {["{SEQ}", "{YYYY}", "{YY}", "{MM}", "{DD}", "{NUMBER}"].map((token) => (
                <Button key={token} small onClick={() => insertToken(token)}>
                  {t(token)}
                </Button>
              ))}
            </Row>
            <p className="muted">
              {t(
                "Tokens: {SEQ}, {YYYY}, {YY}, {MM}, {DD}, {NUMBER}. {YYYY} {MM}: the month the invoice bills. {DD}: the issue date. {NUMBER}: Printed as only.",
              )}
            </p>
            <p className="muted">{t("Restart every year is only for the default series of a legal entity.")}</p>
          </Stack>
        </Form>
      </Card>
    </Stack>
  );
}
