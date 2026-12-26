import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api, Badge, Button, Card, ConfirmDelete, Data, DataTable, ErrorBox, Grid, Hours, LinkButton, Money,
  PageHead, Stack, StatTile, t, useCan, useLive, useMe, useToast, type Page,
} from "../../kit";
import { ActiveBadge, RoleBadges, StatusBadge, usersApi } from "./parts.tsx";
import type { UserRow, UserStats } from "./types/index.ts";

interface Confirm {
  kind: "delete" | "erase";
  user: UserRow;
}

export default function UserList() {
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const can = useCan();
  const me = useMe();
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const stats = useQuery({ queryKey: ["users", "stats"], queryFn: () => api.get<UserStats>(`${usersApi}/stats`) });
  useLive("user.", () => {
    void stats.refetch();
    void client.invalidateQueries({ queryKey: ["users", "list"] });
  });

  const setActive = async (user: UserRow, active: boolean) => {
    try {
      await api.post(`${usersApi}/${user.id}/${active ? "restore" : "archive"}`, {});
      await Promise.all([client.invalidateQueries({ queryKey: ["users"] }), client.invalidateQueries({ queryKey: ["me"] })]);
      toast(active ? t("Person restored") : t("Person archived"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const runConfirm = async () => {
    if (!confirm) return;
    const { kind, user } = confirm;
    if (kind === "delete") {
      await api.del(`${usersApi}/${user.id}`);
      toast(t("Person deleted"));
    } else {
      await api.post(`${usersApi}/${user.id}/erase`, { reason: "admin_gdpr_erase" });
      toast(t("Person anonymized"));
    }
    await Promise.all([client.invalidateQueries({ queryKey: ["users"] }), client.invalidateQueries({ queryKey: ["me"] })]);
    void navigate("/admin/users");
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Manage Users")}
        sub={t("Add, edit, archive or remove people who sign in")}
        actions={can("create_users") ? <LinkButton to="/admin/users/new" variant="primary">{t("Create User")}</LinkButton> : undefined}
      />
      <ErrorBox error={stats.error} retry={() => void stats.refetch()} />
      {stats.data && (
        <Grid min={10}>
          <StatTile label={t("Total Users")} value={<Data>{stats.data.total_users}</Data>} />
          <StatTile tone="good" label={t("Active Users")} value={<Data>{stats.data.active_users}</Data>} />
          <StatTile tone="info" label={t("Administrators")} value={<Data>{stats.data.admin_users}</Data>} />
          <StatTile label={t("Hours Logged")} value={<Hours hours={stats.data.total_hours} />} />
        </Grid>
      )}
      <Card>
        <DataTable<UserRow>
          id="users"
          load={(params) => api.get<Page<UserRow>>(usersApi, params)}
          filters={[{
            name: "active",
            label: t("Status"),
            options: [{ value: "true", label: t("Active") }, { value: "false", label: t("Archived") }],
          }]}
          exports={[{ label: t("CSV"), path: `${usersApi}/export?format=csv` }, { label: t("Excel"), path: `${usersApi}/export?format=xlsx` }]}
          rowLink={(user) => `/admin/users/${user.id}`}
          columns={[
            {
              id: "username",
              label: t("Person"),
              sort: true,
              render: (user) => (
                <span className="stack">
                  <strong data-raw="">{user.username}</strong>
                  {user.full_name && <span className="muted" data-raw="">{user.full_name}</span>}
                  <span className="row">
                    {user.is_admin && <Badge tone="info">{t("Admin Access")}</Badge>}
                    {!user.is_active && <Badge tone="warn">{t("Archived")}</Badge>}
                    {user.client_portal_enabled && <Badge tone="info">{t("Portal")}</Badge>}
                    {user.anonymized_at && <Badge tone="neutral">{t("Anonymized")}</Badge>}
                  </span>
                </span>
              ),
            },
            { id: "roles", label: t("Roles"), render: (user) => <RoleBadges roles={user.roles} /> },
            { id: "email", label: t("Email"), sort: true, render: (user) => user.email ? <Data>{user.email}</Data> : <span className="muted">—</span> },
            { id: "status", label: t("Status"), render: (user) => <StatusBadge status={user.status} /> },
            { id: "total_hours", label: t("Hours"), sort: true, end: true, render: (user) => <Hours hours={user.total_hours} /> },
            { id: "cost_rate", label: t("Cost per hour"), sort: true, end: true, render: (user) => <Money value={user.cost_rate} /> },
            {
              id: "active",
              label: t("Active"),
              render: (user) => <ActiveBadge active={user.is_active} />,
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (user) => (
                <span className="row">
                  {can("edit_users") && <LinkButton to={`/admin/users/${user.id}`} small>{t("Edit")}</LinkButton>}
                  {can({ permission: ["manage_user_roles", "manage_roles"] }) && <LinkButton to={`/admin/users/${user.id}/roles`} small>{t("Roles")}</LinkButton>}
                  {can("view_users") && <LinkButton to={`/admin/users/${user.id}/see-as`} small>{t("See as")}</LinkButton>}
                  {can("edit_users") && (
                    <Button small onClick={() => void setActive(user, !user.is_active)}>
                      {user.is_active ? t("Archive") : t("Restore")}
                    </Button>
                  )}
                  {can("delete_users") && user.id !== me.user.id && !user.anonymized_at && (
                    <>
                      <Button small variant="danger" onClick={() => setConfirm({ kind: "erase", user })}>{t("Erase (GDPR)")}</Button>
                      <Button small variant="danger" onClick={() => setConfirm({ kind: "delete", user })}>{t("Delete")}</Button>
                    </>
                  )}
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No people yet"),
            text: t("Create the first person so that they can sign in."),
            action: can("create_users") ? <LinkButton to="/admin/users/new" variant="primary">{t("Create User")}</LinkButton> : undefined,
          }}
        />
      </Card>
      <ConfirmDelete
        open={confirm !== null}
        title={confirm?.kind === "erase" ? t("Erase User (GDPR)") : t("Delete User")}
        label={confirm?.kind === "erase" ? t("Erase") : t("Delete")}
        lost={confirm?.kind === "erase"
          ? t("Anonymize {name} for GDPR erasure? Personal data is removed and the historical time entries stay under an anonymized name. This cannot be undone.", { name: confirm?.user.username ?? "" })
          : t("Are you sure you want to delete {name}? This cannot be undone. A person with time entries cannot be deleted; erase them instead.", { name: confirm?.user.username ?? "" })}
        onClose={() => setConfirm(null)}
        onDelete={runConfirm}
      />
    </Stack>
  );
}
