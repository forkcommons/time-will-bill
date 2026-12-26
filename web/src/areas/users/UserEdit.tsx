import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Avatar, Button, Card, ConfirmDelete, Data, DateText, ErrorBox, Facts, Form, LinkButton, Loading, Money,
  PageHead, Stack, t, useCan, useMe, useToast, type Values,
} from "../../kit";
import { RoleBadges, usersApi } from "./parts.tsx";
import CostRates from "./CostRates.tsx";
import type { ClientOption, RoleOption, UserDetail } from "./types/index.ts";

export default function UserEdit() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const me = useMe();
  const [confirm, setConfirm] = useState<"delete" | "erase" | null>(null);
  const detail = useQuery({ queryKey: ["user", id], queryFn: () => api.get<UserDetail>(`${usersApi}/${id}`) });
  const roles = useQuery({ queryKey: ["roles", "options"], queryFn: () => api.get<{ items: RoleOption[] }>("/api/v1/roles/options") });
  const clients = useQuery({ queryKey: ["users", "clients"], queryFn: () => api.get<{ items: ClientOption[] }>(`${usersApi}/clients`) });

  const refresh = async () => {
    await Promise.all([client.invalidateQueries({ queryKey: ["user", id] }), client.invalidateQueries({ queryKey: ["users"] }), client.invalidateQueries({ queryKey: ["me"] })]);
  };

  const action = async (run: () => Promise<unknown>, done: string) => {
    try {
      await run();
      await refresh();
      toast(done);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const save = async (values: Values) => {
    const body = {
      username: values.username,
      full_name: values.full_name === "" ? null : values.full_name,
      email: values.email === "" ? null : values.email,
      role: values.role,
      is_active: values.is_active,
      client_portal_enabled: values.client_portal_enabled,
      client_id: values.client_id === "" || values.client_id === null || values.client_id === undefined ? null : Number(values.client_id),
      portal_only: values.portal_only,
      assigned_client_ids: values.assigned_client_ids,
      new_password: values.new_password || null,
      password_confirm: values.password_confirm || null,
      force_password_change: values.force_password_change,
      notification_remind_to_log: Boolean(values.notification_remind_to_log),
      reminder_to_log_time: values.reminder_to_log_time === "" || values.reminder_to_log_time === undefined ? null : values.reminder_to_log_time,
    };
    await api.put(`${usersApi}/${id}`, body);
    await refresh();
    toast(t("User updated successfully"));
    await navigate("/admin/users");
  };

  if (detail.isPending || roles.isPending || clients.isPending) return <Loading />;
  if (detail.error) return <ErrorBox error={detail.error} retry={() => void detail.refetch()} />;
  if (!detail.data) return null;
  const { user, assigned_client_ids, cost_rates } = detail.data;
  const remind = detail.data.notification_remind_to_log;
  const remindTime = detail.data.reminder_to_log_time ?? "";
  const primary = user.roles[0]?.name ?? user.role;
  const roleChoices = roles.data?.items ?? [];
  const options = roleChoices.some((r) => r.name === primary)
    ? roleChoices.map((r) => ({ value: r.name, label: r.name }))
    : [{ value: primary, label: primary }, ...roleChoices.map((r) => ({ value: r.name, label: r.name }))];
  const clientItems = clients.data?.items ?? [];
  const isSelf = user.id === me.user.id;
  const initial = {
    username: user.username,
    full_name: user.full_name ?? "",
    email: user.email ?? "",
    role: primary,
    is_active: user.is_active,
    client_portal_enabled: user.client_portal_enabled,
    client_id: user.client_id ? String(user.client_id) : "",
    portal_only: user.portal_only,
    assigned_client_ids,
    new_password: "",
    password_confirm: "",
    force_password_change: user.password_change_required,
    notification_remind_to_log: remind,
    reminder_to_log_time: remindTime,
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit User")}
        sub={<Data>{user.username}</Data>}
        back={{ to: "/admin/users", label: t("Users") }}
        actions={
          <>
            {can({ permission: ["manage_user_roles", "manage_roles"] }) && <LinkButton to={`/admin/users/${user.id}/roles`}>{t("Manage Roles & Permissions")}</LinkButton>}
            {can("view_users") && <LinkButton to={`/admin/users/${user.id}/see-as`}>{t("See as")}</LinkButton>}
          </>
        }
      />
      <Card title={t("Person")}>
        <div className="row">
          <Avatar name={user.full_name ?? user.username} src={user.avatar_url} size={48} />
          <RoleBadges roles={user.roles} />
        </div>
        <Form
          key={user.id}
          values={initial}
          fields={[
            { name: "username", label: t("Username"), type: "text", required: true, autoComplete: "off" },
            { name: "full_name", label: t("Full name"), type: "text", autoComplete: "off" },
            { name: "email", label: t("Email address"), type: "text", autoComplete: "off" },
            { name: "role", label: t("Role"), type: "choice", required: true, options, help: t('Select the primary role for this person. More roles can be given via "Manage Roles & Permissions".') },
            { name: "is_active", label: t("Active (can sign in)"), type: "switch", help: t("An archived person cannot sign in, is not in choice lists, and keeps their hours. They can come back at any time.") },
            { name: "client_portal_enabled", label: t("Enable Client Portal"), type: "switch" },
            {
              name: "client_id",
              label: t("Assigned client"),
              type: "choice",
              showIf: (v) => Boolean(v.client_portal_enabled),
              options: clientItems.map((c) => ({ value: String(c.id), label: c.name })),
              help: t("Select the client this person should have access to."),
            },
            { name: "portal_only", label: t("Portal only (no main app access)"), type: "switch", showIf: (v) => Boolean(v.client_portal_enabled) },
            {
              name: "assigned_client_ids",
              label: t("Assigned clients (Subcontractor)"),
              type: "multi",
              showIf: (v) => v.role === "subcontractor",
              options: clientItems.map((c) => ({ value: c.id, label: c.name })),
              help: t("When the role is Subcontractor, the person sees only these clients and their projects."),
            },
            { name: "new_password", label: t("New password"), type: "password", autoComplete: "new-password", placeholder: t("Leave blank to keep the current password"), help: t("At least 8 characters.") },
            { name: "password_confirm", label: t("Confirm new password"), type: "password", autoComplete: "new-password" },
            { name: "force_password_change", label: t("Require password change on next sign-in"), type: "switch" },
            { name: "notification_remind_to_log", label: t("Remind me to log time"), type: "switch" },
            { name: "reminder_to_log_time", label: t("Reminder time (your timezone)"), type: "time", showIf: (v) => Boolean(v.notification_remind_to_log) },
          ]}
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/admin/users")}
          onSubmit={save}
        />
      </Card>
      <Card title={t("Actions")}>
        <Stack>
          <div className="row">
            {can("edit_users") && (
              <Button onClick={() => void action(() => api.post(`${usersApi}/${user.id}/${user.is_active ? "archive" : "restore"}`, {}), user.is_active ? t("Person archived") : t("Person restored"))}>
                {user.is_active ? t("Archive person") : t("Restore person")}
              </Button>
            )}
            {can("create_users") && (
              <Button onClick={() => void action(() => api.post(`${usersApi}/${user.id}/invite`, {}), t("Invitation sent"))}>{t("Send invitation")}</Button>
            )}
            {can("delete_users") && !isSelf && !user.anonymized_at && (
              <>
                <Button variant="danger" onClick={() => setConfirm("erase")}>{t("Erase (GDPR)")}</Button>
                <Button variant="danger" onClick={() => setConfirm("delete")}>{t("Delete")}</Button>
              </>
            )}
          </div>
          {cost_rates.length > 0 && (
            <Stack gap="small">
              <h3>{t("What this person costs")}</h3>
              <p className="muted">{t("Hourly cost is used only for internal profit reporting. It never changes a bill or a price.")}</p>
              <ul>
                {cost_rates.map((row) => (
                  <li key={row.id} className="row">
                    <span>{row.start_date ? <DateText value={row.start_date} /> : t("From the start")}</span>
                    <Money value={row.cost_rate} />
                  </li>
                ))}
              </ul>
            </Stack>
          )}
        </Stack>
      </Card>
      {me.user.is_admin && <CostRates userId={id} />}
      <Card title={t("Person facts")}>
        <Facts items={[
          [t("Member since"), <DateText value={user.created_at} />],
          [t("Last sign-in"), <DateText value={user.last_login} />],
          [t("Hours"), <Data>{user.total_hours}</Data>],
          [t("Status"), <Data>{user.status}</Data>],
        ]} />
      </Card>
      <ConfirmDelete
        open={confirm !== null}
        title={confirm === "erase" ? t("Erase User (GDPR)") : t("Delete User")}
        label={confirm === "erase" ? t("Erase") : t("Delete")}
        lost={confirm === "erase"
          ? t("Anonymize {name} for GDPR erasure? Personal data is removed and the historical time entries stay under an anonymized name. This cannot be undone.", { name: user.username })
          : t("Are you sure you want to delete {name}? This cannot be undone. A person with time entries cannot be deleted; erase them instead.", { name: user.username })}
        onClose={() => setConfirm(null)}
        onDelete={async () => {
          if (confirm === "erase") {
            await api.post(`${usersApi}/${user.id}/erase`, { reason: "admin_gdpr_erase" });
          } else {
            await api.del(`${usersApi}/${user.id}`);
          }
          await client.invalidateQueries({ queryKey: ["users"] });
          toast(confirm === "erase" ? t("Person anonymized") : t("Person deleted"));
          await navigate("/admin/users");
        }}
      />
    </Stack>
  );
}
