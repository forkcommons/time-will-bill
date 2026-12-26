import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, t, useToast, type Values } from "../../kit";
import { clientBody, clientFields } from "./fields.ts";
import { clientsApi } from "./parts.tsx";
import type { Client, CustomFieldsReply } from "./types/index.ts";

export default function ClientCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const defs = useQuery({
    queryKey: ["clients", "custom-fields"],
    queryFn: () => api.get<CustomFieldsReply>(`${clientsApi}/custom-fields`),
  });
  const create = async (values: Values) => {
    const reply = await api.post<{ client: Client }>(clientsApi, clientBody(values));
    await client.invalidateQueries({ queryKey: ["clients"] });
    toast(t("Client created successfully"));
    await navigate(`/clients/${reply.client.id}`);
  };
  return (
    <>
      <PageHead
        title={t("Create Client")}
        sub={t("Add a new client to manage related projects and billing.")}
        back={{ to: "/clients", label: t("Back to Clients") }}
      />
      <ErrorBox error={defs.error} retry={() => void defs.refetch()} />
      {defs.isPending && <Loading />}
      {defs.data && (
        <Card>
          <Form
            fields={clientFields(defs.data.custom_fields, false, [])}
            values={{ billable: true, prepaid_reset_day: 1 }}
            submitLabel={t("Create Client")}
            onCancel={() => void navigate("/clients")}
            onSubmit={create}
          />
        </Card>
      )}
    </>
  );
}
