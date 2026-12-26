import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api, Badge, Button, Card, ConfirmDelete, Data, DataTable, ErrorBox, Grid, LinkButton, PageHead, Stack,
  StatTile, t, useCan, useToast, type Page,
} from "../../kit";
import { rolesApi } from "./parts.tsx";
import type { RoleRow, RoleStats } from "./types/index.ts";

type RolesPage = Page<RoleRow> & { stats: RoleStats };

export default function RoleList() {
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const [removing, setRemoving] = useState<RoleRow | null>(null);
  const stats = useQuery({ queryKey: ["roles", "stats"], queryFn: () => api.get<RolesPage>(rolesApi, { per_page: 1 }) });
  return (
    <Stack gap="large">
      <PageHead
        title={t("Roles & Permissions")}
        sub={t("Manage roles and their permissions")}
        actions={
          <>
            {can({ permission: ["view_permissions", "manage_roles"] }) && <LinkButton to="/admin/permissions">{t("View Permissions")}</LinkButton>}
            {can("manage_roles") && <LinkButton to="/admin/roles/new" variant="primary">{t("Create Role")}</LinkButton>}
          </>
        }
      />
      <ErrorBox error={stats.error} retry={() => void stats.refetch()} />
      {stats.data && (
        <Grid min={10}>
          <StatTile label={t("Total Roles")} value={<Data>{stats.data.stats.total_roles}</Data>} />
          <StatTile tone="info" label={t("System Roles")} value={<Data>{stats.data.stats.system_roles}</Data>} />
          <StatTile label={t("Custom Roles")} value={<Data>{stats.data.stats.custom_roles}</Data>} />
          <StatTile tone="good" label={t("Assigned Users")} value={<Data>{stats.data.stats.assigned_users}</Data>} />
        </Grid>
      )}
      <Card>
        <DataTable<RoleRow>
          id="roles"
          load={(params) => api.get<Page<RoleRow>>(rolesApi, params)}
          rowLink={(role) => `/admin/roles/${role.id}`}
          columns={[
            {
              id: "name",
              label: t("Role Name"),
              sort: true,
              render: (role) => (
                <span className="row">
                  <strong data-raw="">{role.name}</strong>
                  {role.is_system_role && <Badge tone="info">{t("System")}</Badge>}
                </span>
              ),
            },
            { id: "description", label: t("Description"), sort: true, render: (role) => role.description ? <Data>{role.description}</Data> : <span className="muted">—</span> },
            { id: "permission_count", label: t("Permissions"), end: true, render: (role) => <Data>{role.permission_count}</Data> },
            { id: "user_count", label: t("Users"), end: true, render: (role) => <Data>{role.user_count}</Data> },
            {
              id: "actions",
              label: t("Actions"),
              render: (role) => (
                <span className="row">
                  <LinkButton to={`/admin/roles/${role.id}`} small>{t("View")}</LinkButton>
                  {can("manage_roles") && <LinkButton to={`/admin/roles/${role.id}/edit`} small>{t("Edit")}</LinkButton>}
                  {can("manage_roles") && !role.is_system_role && (
                    <Button small variant="danger" onClick={() => setRemoving(role)}>{t("Delete")}</Button>
                  )}
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No Roles Yet"),
            text: t("Create roles to group permissions and assign them to users."),
            action: can("manage_roles") ? <LinkButton to="/admin/roles/new" variant="primary">{t("Create Role")}</LinkButton> : undefined,
          }}
        />
      </Card>
      <Card title={t("About Roles & Permissions")}>
        <p>{t("Roles are collections of permissions that can be assigned to users. System roles are predefined and cannot be deleted or renamed, but custom roles can be created for your specific needs.")}</p>
      </Card>
      <ConfirmDelete
        open={removing !== null}
        title={t("Delete Role")}
        label={t("Delete")}
        lost={t('Are you sure you want to delete the role "{name}"?', { name: removing?.name ?? "" })}
        onClose={() => setRemoving(null)}
        onDelete={async () => {
          if (!removing) return;
          await api.del(`${rolesApi}/${removing.id}`);
          await client.invalidateQueries({ queryKey: ["roles"] });
          toast(t("Role deleted"));
        }}
      />
    </Stack>
  );
}
