import { useQuery } from "@tanstack/react-query";
import { api, Card, Data, ErrorBox, LinkButton, Loading, PageHead, Stack, t } from "../../kit";
import { groupPermissions } from "./parts.tsx";
import type { PermissionRow } from "./types/index.ts";

export default function Permissions() {
  const list = useQuery({ queryKey: ["permissions"], queryFn: () => api.get<{ items: PermissionRow[] }>("/api/v1/permissions") });
  return (
    <Stack gap="large">
      <PageHead
        title={t("System Permissions")}
        sub={t("All available permissions in the system")}
        actions={<LinkButton to="/admin/roles">{t("Back to Roles")}</LinkButton>}
      />
      <ErrorBox error={list.error} retry={() => void list.refetch()} />
      {list.isPending && <Loading />}
      {list.data && groupPermissions(list.data.items).map(([category, perms]) => (
        <Card key={category}>
          <h2><Data>{category.replaceAll("_", " ")}</Data></h2>
          <p className="muted">{t("{count} permissions", { count: perms.length })}</p>
          <Stack>
            {perms.map((p) => (
              <div key={p.id}>
                <strong><Data>{p.name.replaceAll("_", " ")}</Data></strong>
                <p className="muted">{p.description ? <Data>{p.description}</Data> : t("No description available")}</p>
              </div>
            ))}
          </Stack>
        </Card>
      ))}
      <Card title={t("About Permissions")}>
        <p>{t("Permissions define what actions users can perform in the system. These permissions are assigned to roles, and roles are assigned to users. This provides a flexible and granular access control system.")}</p>
      </Card>
    </Stack>
  );
}
