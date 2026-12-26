import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, Data, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { groupPermissions, usersApi } from "./parts.tsx";
import type { ManageRolesView } from "./types/index.ts";

export default function UserRoles() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const view = useQuery({ queryKey: ["user", id, "roles"], queryFn: () => api.get<ManageRolesView>(`${usersApi}/${id}/roles`) });
  const save = async (values: Values) => {
    await api.put(`${usersApi}/${id}/roles`, { roles: values.roles });
    await Promise.all([
      client.invalidateQueries({ queryKey: ["user", id] }),
      client.invalidateQueries({ queryKey: ["users"] }),
      client.invalidateQueries({ queryKey: ["me"] }),
    ]);
    toast(t("User roles updated successfully"));
    await navigate(`/admin/users/${id}`);
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Manage Roles & Permissions")}
        sub={<Data>{view.data?.username ?? ""}</Data>}
        back={{ to: `/admin/users/${id}`, label: t("Back to User") }}
      />
      <ErrorBox error={view.error} retry={() => void view.refetch()} />
      {view.isPending && <Loading />}
      {view.data && (
        <>
          <Card title={t("Assign Roles")}>
            <Form
              key={view.data.user_id}
              values={{ roles: view.data.assigned }}
              fields={[{
                name: "roles",
                label: t("Roles"),
                type: "multi",
                options: view.data.roles.map((r) => ({ value: r.id, label: r.name })),
                help: t("Select the roles this person should have. People inherit all permissions from their roles."),
              }]}
              submitLabel={t("Update Roles")}
              cancelLabel={t("Cancel")}
              onCancel={() => void navigate(`/admin/users/${id}`)}
              onSubmit={save}
            />
            <ul>
              {view.data.roles.map((role) => (
                <li key={role.id} className="row">
                  <strong><Data>{role.name}</Data></strong>
                  {role.description && <span className="muted"><Data>{role.description}</Data></span>}
                  <span className="muted">{t("{count} permissions", { count: role.permission_count })}</span>
                </li>
              ))}
            </ul>
          </Card>
          <Card title={t("Current Effective Permissions")}>
            {view.data.permissions.length === 0 ? (
              <p className="muted">{t("No permissions (assign roles to grant permissions)")}</p>
            ) : (
              <Stack>
                {groupPermissions(view.data.permissions).map(([category, perms]) => (
                  <div key={category}>
                    <h3><Data>{category.replaceAll("_", " ")}</Data></h3>
                    <div className="row">
                      {perms.map((p) => (
                        <span key={p.id} className="chip" title={p.description ?? undefined}><Data>{p.name.replaceAll("_", " ")}</Data></span>
                      ))}
                    </div>
                  </div>
                ))}
              </Stack>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
