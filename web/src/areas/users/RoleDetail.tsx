import { useQuery } from "@tanstack/react-query";
import { Link, useParams } from "react-router";
import { api, Badge, Card, Data, DateText, ErrorBox, Facts, LinkButton, Loading, PageHead, Stack, t, useCan } from "../../kit";
import { groupPermissions, rolesApi } from "./parts.tsx";
import type { RoleDetailView } from "./types/index.ts";

export default function RoleDetail() {
  const { id = "" } = useParams();
  const can = useCan();
  const view = useQuery({ queryKey: ["role", id], queryFn: () => api.get<RoleDetailView>(`${rolesApi}/${id}`) });
  return (
    <Stack gap="large">
      <PageHead
        title={view.data ? view.data.name : t("Role")}
        raw={Boolean(view.data)}
        sub={view.data?.description ?? undefined}
        back={{ to: "/admin/roles", label: t("Back to Roles") }}
        actions={can("manage_roles") ? <LinkButton to={`/admin/roles/${id}/edit`} variant="primary">{t("Edit Role")}</LinkButton> : undefined}
      />
      <ErrorBox error={view.error} retry={() => void view.refetch()} />
      {view.isPending && <Loading />}
      {view.data && (
        <>
          <Card title={t("Role Information")}>
            <Facts items={[
              [t("Type"), view.data.is_system_role ? <Badge tone="info">{t("System Role")}</Badge> : <Badge tone="neutral">{t("Custom Role")}</Badge>],
              [t("Total Permissions"), <Data>{view.data.permission_count}</Data>],
              [t("Assigned Users"), <Data>{view.data.user_count}</Data>],
              [t("Created"), <DateText value={view.data.created_at} />],
            ]} />
          </Card>
          <Card title={t("Users with this Role")}>
            {view.data.users.length === 0 ? (
              <p className="muted">{t("No users assigned to this role yet.")}</p>
            ) : (
              <ul>
                {view.data.users.map((person) => (
                  <li key={person.id} className="row between">
                    <span><Data>{person.username}</Data></span>
                    <Link to={`/admin/users/${person.id}`}>{t("View")}</Link>
                  </li>
                ))}
              </ul>
            )}
          </Card>
          <Card title={t("Permissions")}>
            {view.data.permissions.length === 0 ? (
              <p className="muted">{t("This role has no permissions assigned.")}</p>
            ) : (
              <Stack gap="large">
                {groupPermissions(view.data.permissions).map(([category, perms]) => (
                  <section key={category} className="stack">
                    <h3><Data>{category.replaceAll("_", " ")}</Data></h3>
                    <ul>
                      {perms.map((p) => (
                        <li key={p.id}>
                          <strong><Data>{p.name.replaceAll("_", " ")}</Data></strong>
                          {p.description && <span className="muted"> <Data>{p.description}</Data></span>}
                        </li>
                      ))}
                    </ul>
                  </section>
                ))}
              </Stack>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
