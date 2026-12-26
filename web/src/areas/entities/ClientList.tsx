import { useQuery } from "@tanstack/react-query";
import { Link, useParams } from "react-router";
import { api, Card, Data, ErrorBox, LinkButton, Loading, PageHead, Stack, t } from "../../kit";
import { clientEntitiesApi, StatusBadge } from "./parts.tsx";
import type { ClientEntitiesReply } from "./types/index.ts";

export default function ClientEntities() {
  const { client_id: clientId } = useParams();
  const query = useQuery({
    queryKey: ["client-entities", clientId],
    queryFn: () => api.get<ClientEntitiesReply>(clientEntitiesApi(clientId ?? "")),
    enabled: clientId !== undefined,
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const { client, can_edit: canEdit, entities } = query.data;
  const add = canEdit ? (
    <LinkButton to={`/clients/${clientId}/legal-entities/new`} variant="primary">
      {t("Add legal entity")}
    </LinkButton>
  ) : undefined;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Legal entities")}
        sub={
          <>
            <Data>{client.name}</Data> · {t("Bill to on invoices")}
          </>
        }
        back={{ to: `/clients/${clientId}`, label: t("Back to client") }}
        actions={add}
      />
      <Card>
        {entities.length === 0 ? (
          <p className="muted">{t("None yet. Invoices use the client's own details from Edit Client.")}</p>
        ) : (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Legal name")}</th>
                  <th scope="col">{t("Country")}</th>
                  <th scope="col">{t("Registration number")}</th>
                  <th scope="col">{t("VAT no.")}</th>
                  <th scope="col">{t("Status")}</th>
                </tr>
              </thead>
              <tbody>
                {entities.map((entity) => (
                  <tr key={entity.id} className={entity.is_active ? undefined : "muted"}>
                    <td data-label={t("Legal name")}>
                      {canEdit ? (
                        <Link to={`/clients/${clientId}/legal-entities/${entity.id}`}>
                          <Data>{entity.legal_name}</Data>
                        </Link>
                      ) : (
                        <Data>{entity.legal_name}</Data>
                      )}
                    </td>
                    <td data-label={t("Country")}>{entity.country ? <Data>{entity.country}</Data> : <span className="muted">—</span>}</td>
                    <td data-label={t("Registration number")}>
                      {entity.registration_number ? <Data>{entity.registration_number}</Data> : <span className="muted">—</span>}
                    </td>
                    <td data-label={t("VAT no.")}>{entity.vat_number ? <Data>{entity.vat_number}</Data> : <span className="muted">—</span>}</td>
                    <td data-label={t("Status")}><StatusBadge status={entity.status} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </Stack>
  );
}
