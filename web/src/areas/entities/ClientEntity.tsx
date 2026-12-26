import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  ApiError,
  Button,
  Card,
  ConfirmDelete,
  ErrorBox,
  Form,
  Grid,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { clientEntitiesApi, statuses } from "./parts.tsx";
import type { ClientEntityInputDto, ClientEntityPage, ClientEntityReply, ClientNewPage } from "./types/index.ts";

const entityFields = (): Field[] => [
  { name: "legal_name", label: t("Legal name"), type: "text", required: true, maxLength: 255 },
  { name: "registration_number", label: t("Registration number"), type: "text", maxLength: 100 },
  { name: "vat_number", label: t("VAT no."), type: "text", maxLength: 100, placeholder: t("if registered") },
  { name: "country", label: t("Country code"), type: "text", maxLength: 2, help: t("Two letters, ISO 3166") },
  { name: "address", label: t("Address"), type: "textarea" },
  { name: "email", label: t("E-mail for invoices"), type: "text", maxLength: 200 },
  { name: "status", label: t("Status"), type: "choice", required: true, options: statuses() },
];

function bodyOf(values: Values): ClientEntityInputDto {
  return {
    legal_name: String(values.legal_name ?? ""),
    registration_number: String(values.registration_number ?? ""),
    vat_number: String(values.vat_number ?? ""),
    country: String(values.country ?? ""),
    address: String(values.address ?? ""),
    email: String(values.email ?? ""),
    status: String(values.status ?? "active"),
  };
}

export default function ClientEntityPageView() {
  const { client_id: clientId, entity_id: entityId } = useParams();
  const editing = entityId !== undefined;
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const query = useQuery({
    queryKey: ["client-entity", clientId, entityId ?? "new"],
    queryFn: () =>
      editing
        ? api.get<ClientEntityPage>(`${clientEntitiesApi(clientId ?? "")}/${entityId}`)
        : api.get<ClientNewPage>(`${clientEntitiesApi(clientId ?? "")}/new`),
    enabled: clientId !== undefined,
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const clientRecord = query.data.client;
  const entity = editing ? (query.data as ClientEntityPage).entity : undefined;
  const listUrl = `/clients/${clientId}/legal-entities`;
  const clientUrl = `/clients/${clientId}`;
  const initial: Values = entity
    ? {
        legal_name: entity.legal_name,
        registration_number: entity.registration_number ?? "",
        vat_number: entity.vat_number ?? "",
        country: entity.country ?? "",
        address: entity.address ?? "",
        email: entity.email ?? "",
        status: entity.status,
      }
    : {
        legal_name: "",
        registration_number: "",
        vat_number: "",
        country: "",
        address: "",
        email: "",
        status: "active",
      };

  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["client-entities", clientId] }),
      client.invalidateQueries({ queryKey: ["client-entity", clientId] }),
    ]);
  };

  const save = async (values: Values) => {
    if (editing) {
      await api.put<ClientEntityReply>(`${clientEntitiesApi(clientId ?? "")}/${entityId}`, bodyOf(values));
      toast(t("Legal entity saved"));
    } else {
      await api.post<ClientEntityReply>(clientEntitiesApi(clientId ?? ""), bodyOf(values));
      toast(t("Legal entity added"));
    }
    await refresh();
    await navigate(listUrl);
  };

  const archive = async () => {
    try {
      const reply = await api.post<ClientEntityReply>(`${clientEntitiesApi(clientId ?? "")}/${entityId}/archive`, {});
      await refresh();
      toast(reply.client_entity.is_active ? t("Legal entity restored") : t("Legal entity archived"));
    } catch (e) {
      toast(e instanceof ApiError ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const remove = async () => {
    await api.del(`${clientEntitiesApi(clientId ?? "")}/${entityId}`);
    await refresh();
    toast(t("Legal entity deleted"));
    await navigate(listUrl);
  };

  const actions = entity && (
    <>
      <Button small onClick={() => void archive()}>
        {entity.is_active ? t("Archive") : t("Restore")}
      </Button>
      <Button
        small
        variant="danger"
        disabled={entity.is_used}
        title={entity.is_used ? t("Used on invoices, archive it instead") : undefined}
        onClick={() => setAsking(true)}
      >
        {t("Delete")}
      </Button>
    </>
  );

  return (
    <Stack gap="large">
      <PageHead
        title={entity ? entity.legal_name : t("Add legal entity")}
        raw={Boolean(entity)}
        sub={
          <>
            {t("Legal entity of {client}", { client: clientRecord.name })}
          </>
        }
        back={{ to: clientUrl, label: t("Back to client") }}
        actions={actions}
      />
      {entity?.is_used && <p className="muted">{t("Used on invoices, archive it instead")}</p>}
      <Grid min={20}>
        <Card>
          <Form
            fields={entityFields()}
            values={initial}
            submitLabel={t("Save")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate(listUrl)}
            onSubmit={save}
          />
        </Card>
        <Card title={t("Help")}>
          <p>{t("The client is the brand; its legal entities are who you actually bill. Pick one as Bill to on an invoice.")}</p>
          <p>{t("A client without legal entities is billed with its own details, as before.")}</p>
          <p>{t("An entity can be deleted until it is used on an invoice. After that, archive it.")}</p>
        </Card>
      </Grid>
      <ConfirmDelete
        open={asking}
        title={t("Delete legal entity")}
        lost={t("The legal entity is lost. Invoices that already use it keep their copy.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
