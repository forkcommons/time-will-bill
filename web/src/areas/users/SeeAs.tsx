import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Badge, Card, Data, ErrorBox, Facts, LinkButton, Loading, PageHead, Stack, t, useCan } from "../../kit";
import { RoleBadges, usersApi } from "./parts.tsx";
import type { SeeAs as SeeAsView } from "./types/index.ts";

export default function SeeAs() {
  const { id = "" } = useParams();
  const can = useCan();
  const view = useQuery({ queryKey: ["user", id, "see-as"], queryFn: () => api.get<SeeAsView>(`${usersApi}/${id}/see-as`) });
  return (
    <Stack gap="large">
      <PageHead
        title={t("See as")}
        sub={<Data>{view.data?.username ?? ""}</Data>}
        back={{ to: "/admin/users", label: t("Users") }}
        actions={can("edit_users") ? <LinkButton to={`/admin/users/${id}`}>{t("Edit")}</LinkButton> : undefined}
      />
      <ErrorBox error={view.error} retry={() => void view.refetch()} />
      {view.isPending && <Loading />}
      {view.data && (
        <>
          <Card title={t("What this person sees")}>
            <Facts items={[
              [t("Person"), <Data>{view.data.full_name ?? view.data.username}</Data>],
              [t("Role"), <Data>{view.data.role}</Data>],
              [t("Roles"), <RoleBadges roles={view.data.roles} />],
              [t("Admin"), <Badge tone={view.data.is_admin ? "info" : "neutral"}>{view.data.is_admin ? t("Yes") : t("No")}</Badge>],
              [t("Prices"), <Badge tone={view.data.see_prices ? "good" : "warn"}>{view.data.see_prices ? t("Can see prices") : t("No prices")}</Badge>],
              [t("Costs"), <Badge tone={view.data.see_costs ? "good" : "warn"}>{view.data.see_costs ? t("Can see costs") : t("No costs")}</Badge>],
            ]} />
          </Card>
          <Card title={t("Modules")}>
            {view.data.module_names.length === 0 ? (
              <p className="muted">{t("No modules are on for this person.")}</p>
            ) : (
              <div className="row">
                {view.data.module_names.map((name) => <span key={name} className="chip"><Data>{name}</Data></span>)}
              </div>
            )}
          </Card>
          <Card title={t("Permissions")}>
            {view.data.permissions.length === 0 ? (
              <p className="muted">{t("No permissions (assign roles to grant permissions)")}</p>
            ) : (
              <div className="row">
                {view.data.permissions.map((name) => <span key={name} className="chip"><Data>{name.replaceAll("_", " ")}</Data></span>)}
              </div>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
