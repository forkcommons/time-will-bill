import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, ConfirmDelete, DataTable, LinkButton, PageHead, Stack, t, useLive, useToast, type Page } from "../../kit";
import { ActiveBadge, POLICIES } from "./parts.tsx";
import type { Policy } from "./types/index.ts";

export default function ReminderPolicyList() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<Policy | null>(null);
  useLive("reminder_policy.", () => void client.invalidateQueries({ queryKey: ["reminder-policies"] }));
  const refresh = () => client.invalidateQueries({ queryKey: ["reminder-policies"] });
  const remove = async () => {
    if (!deleting) return;
    await api.del(`${POLICIES}/${deleting.id}`);
    await refresh();
    toast(t("Reminder policy deleted"));
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Reminder Policies")}
        sub={t("Sets of reminder levels that bills follow before and after their due date")}
        actions={<LinkButton to="/admin/reminder-policies/new" variant="primary">{t("New Policy")}</LinkButton>}
      />
      <DataTable<Policy>
        id="reminder-policies"
        load={async (params): Promise<Page<Policy>> => {
          const reply = await api.get<{ policies: Policy[] }>(POLICIES, params);
          return { items: reply.policies, total: reply.policies.length, page: 1, per_page: Math.max(25, reply.policies.length) };
        }}
        search={false}
        rowLink={(policy) => `/admin/reminder-policies/${policy.id}/edit`}
        columns={[
          { id: "name", label: t("Name"), render: (policy) => policy.name },
          { id: "active", label: t("Active"), render: (policy) => <ActiveBadge active={policy.active} /> },
          { id: "is_default", label: t("Default"), render: (policy) => (policy.is_default ? <Badge tone="info">{t("System Default")}</Badge> : <span className="muted">—</span>) },
          {
            id: "levels",
            label: t("Levels"),
            end: true,
            render: (policy) =>
              policy.levels.length === 1
                ? t("{count} level", { count: 1 })
                : t("{count} levels", { count: policy.levels.length }),
          },
          {
            id: "actions",
            label: t("Actions"),
            render: (policy) => (
              <span className="row">
                <LinkButton to={`/admin/reminder-policies/${policy.id}/edit`} small>{t("Edit")}</LinkButton>
                <Button small variant="danger" onClick={() => setDeleting(policy)}>{t("Delete")}</Button>
              </span>
            ),
          },
        ]}
        empty={{
          title: t("No reminder policies yet"),
          text: t("Add a policy with the days on which a bill gets a reminder, and optional late fees."),
          action: <LinkButton to="/admin/reminder-policies/new" variant="primary">{t("New Policy")}</LinkButton>,
        }}
      />
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Reminder Policy")}
        lost={t("The policy and its levels are removed. This cannot be undone.")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
