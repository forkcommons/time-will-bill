import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams, useSearchParams } from "react-router";
import {
  api,
  ApiError,
  Button,
  Card,
  ConfirmDelete,
  Data,
  ErrorBox,
  Form,
  Grid,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  toOutput,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { legalEntitiesApi, statuses } from "./parts.tsx";
import type { AccountInputDto, AccountPage, EntityRecord } from "./types/index.ts";

const accountFields = (): Field[] => [
  { name: "bank_name", label: t("Bank, short name for lists"), type: "text", maxLength: 120 },
  {
    name: "currency",
    label: t("Currency"),
    type: "text",
    required: true,
    maxLength: 3,
    help: t("Three letters, ISO 4217"),
  },
  { name: "status", label: t("Status"), type: "choice", required: true, options: statuses() },
  { name: "iban", label: t("IBAN"), type: "text", required: true, maxLength: 64 },
  {
    name: "details_text",
    label: t("As printed on documents"),
    type: "textarea",
    help: t("Typed by hand: bank, SWIFT, beneficiary, intermediary banks. {IBAN} is filled from the field above."),
  },
];

function bodyOf(values: Values): AccountInputDto {
  return {
    bank_name: String(values.bank_name ?? ""),
    currency: String(values.currency ?? ""),
    status: String(values.status ?? "active"),
    iban: String(values.iban ?? ""),
    details_text: String(values.details_text ?? ""),
  };
}

export default function AccountPageView() {
  const { id, account_id: accountId } = useParams();
  const [search] = useSearchParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const isNew = accountId === undefined;
  const created = isNew && search.get("created") === "1";
  const [asking, setAsking] = useState(false);
  const [version, setVersion] = useState(0);
  const [live, setLive] = useState<Values>({});
  const [anotherError, setAnotherError] = useState<unknown>(null);

  const entityQuery = useQuery({
    queryKey: ["entity", id],
    queryFn: () => api.get<EntityRecord>(`${legalEntitiesApi}/${id}`),
    enabled: isNew && id !== undefined,
  });
  const accountQuery = useQuery({
    queryKey: ["account", id, accountId],
    queryFn: () => api.get<AccountPage>(`${legalEntitiesApi}/${id}/accounts/${accountId}`),
    enabled: !isNew && id !== undefined && accountId !== undefined,
  });
  const error = isNew ? entityQuery.error : accountQuery.error;
  if (isNew ? !entityQuery.data : !accountQuery.data) {
    return error ? <ErrorBox error={error} retry={() => void (isNew ? entityQuery.refetch() : accountQuery.refetch())} /> : <Loading />;
  }
  const entity = isNew ? entityQuery.data!.billing_entity : accountQuery.data!.entity;
  const account = isNew ? undefined : accountQuery.data!.payment_account;
  const initial: Values = account
    ? {
        bank_name: account.bank_name ?? "",
        currency: account.currency,
        status: account.status,
        iban: account.iban,
        details_text: account.details_text ?? "",
      }
    : { bank_name: "", currency: "", status: "active", iban: "", details_text: "" };
  const current = { ...initial, ...live };
  const entityUrl = `/legal-entities/${id}`;

  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["entities"] }),
      client.invalidateQueries({ queryKey: ["entity", id] }),
      client.invalidateQueries({ queryKey: ["account", id, accountId] }),
    ]);
  };

  const save = async (values: Values) => {
    if (isNew) {
      await api.post(`${legalEntitiesApi}/${id}/accounts`, bodyOf(values));
      await refresh();
      toast(t("Payment account created"));
    } else {
      await api.put(`${legalEntitiesApi}/${id}/accounts/${accountId}`, bodyOf(values));
      await refresh();
      toast(t("Payment account saved"));
    }
    await navigate(entityUrl);
  };

  const saveAnother = async () => {
    setAnotherError(null);
    try {
      const out: Values = {};
      for (const field of accountFields()) {
        out[field.name] = toOutput(field, current[field.name]);
      }
      await api.post(`${legalEntitiesApi}/${id}/accounts`, bodyOf(out));
      await refresh();
      toast(t("Payment account created"));
      setLive({});
      setVersion((v) => v + 1);
    } catch (e) {
      setAnotherError(e);
    }
  };

  const archive = async () => {
    try {
      const reply = await api.post<AccountPage>(`${legalEntitiesApi}/${id}/accounts/${accountId}/archive`, {});
      await refresh();
      toast(reply.payment_account.is_active ? t("Payment account restored") : t("Payment account archived"));
    } catch (e) {
      toast(e instanceof ApiError ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const remove = async () => {
    await api.del(`${legalEntitiesApi}/${id}/accounts/${accountId}`);
    await refresh();
    toast(t("Payment account deleted"));
    await navigate(entityUrl);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={account ? account.label : t("Add payment account")}
        raw={Boolean(account)}
        sub={<Data>{entity.short_name}</Data>}
        back={{ to: entityUrl, label: t("Back to the entity") }}
        actions={
          account && (
            <>
              <Button small onClick={() => void archive()}>
                {account.is_active ? t("Archive") : t("Restore")}
              </Button>
              <Button
                small
                variant="danger"
                disabled={account.is_used}
                title={account.is_used ? t("Used on an invoice, archive it instead") : undefined}
                onClick={() => setAsking(true)}
              >
                {t("Delete")}
              </Button>
            </>
          )
        }
      />
      {account?.is_used && <p className="muted">{t("Used on an invoice, archive it instead")}</p>}
      {created && (
        <div role="status">
          <strong>{t("Legal entity created.")}</strong>{" "}
          {t("Add the account clients pay to, so invoices from this entity show payment details. You can skip this and add it later.")}{" "}
          <Link to={entityUrl}>{t("Skip, add later")}</Link>
        </div>
      )}
      <Grid min={20}>
        <Card>
          <Form
            key={version}
            fields={accountFields()}
            values={{ ...initial, ...live }}
            submitLabel={isNew ? t("Save account") : t("Save")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate(entityUrl)}
            onChange={(next) => setLive(next)}
            onSubmit={save}
          >
            {isNew && (
              <Stack gap="small">
                <ErrorBox error={anotherError} />
                <Row>
                  <Button onClick={() => void saveAnother()}>{t("Save and add another")}</Button>
                </Row>
              </Stack>
            )}
          </Form>
        </Card>
        <Card title={t("Help")}>
          <p>{t("One record per IBAN and currency. If one IBAN takes USD and EUR, add two accounts.")}</p>
          <p>{t("An invoice offers the active accounts of its entity. Picking one sets the invoice currency.")}</p>
        </Card>
      </Grid>
      <ConfirmDelete
        open={asking}
        title={t("Delete payment account")}
        lost={t("The payment account is lost. Add it again if you need it.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
