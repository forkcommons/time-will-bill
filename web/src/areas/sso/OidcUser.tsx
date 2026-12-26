import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Badge,
  Card,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Grid,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
} from "../../kit";
import type { OidcUserDetail } from "./types/index.ts";
import { ssoApi , Wrap } from "./parts.tsx";

export default function OidcUserPage() {
  const { id } = useParams();
  const query = useQuery({
    queryKey: ["sso", "oidc", "user", id],
    queryFn: () => api.get<OidcUserDetail>(`${ssoApi}/oidc/users/${id ?? ""}`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const { user, project_count, time_entry_count, task_count, has_active_timer } = query.data;
  const language = user.preferred_language ?? "en";
  const theme = user.theme_preference ?? "system";
  return (
    <Stack gap="large">
      <PageHead
        title={t("OIDC user details")}
        sub={t("Profile and OpenID Connect identity for this person.")}
        back={{ to: "/admin/sso/oidc", label: t("OpenID Connect") }}
        actions={
          <>
            <LinkButton to={`/admin/users/${user.id}/edit`}>{t("Edit user")}</LinkButton>
            <LinkButton to="/admin/users">{t("View all users")}</LinkButton>
          </>
        }
      />
      <Grid min={20}>
        <Card title={t("User profile")}>
          <Facts
            items={[
              [t("Username"), <Wrap><Data>{user.username}</Data></Wrap>],
              [t("E-mail"), user.email ? <Wrap><Data>{user.email}</Data></Wrap> : <span className="muted">—</span>],
              [t("Full name"), user.full_name ? <Wrap><Data>{user.full_name}</Data></Wrap> : <span className="muted">—</span>],
              [t("Role"), <Badge tone={user.is_admin ? "bad" : "info"}>{user.is_admin ? t("Admin") : t("User")}</Badge>],
              [t("Status"), <Badge tone={user.is_active ? "good" : "neutral"}>{user.is_active ? t("Active") : t("Inactive")}</Badge>],
              [t("Preferred language"), <Wrap><Data>{language}</Data></Wrap>],
              [t("Theme"), <Wrap><Data>{theme}</Data></Wrap>],
              [t("Created at"), <DateText value={user.created_at} />],
              [t("Last sign-in"), user.last_login ? <DateText value={user.last_login} /> : <span className="muted">{t("Never")}</span>],
            ]}
          />
        </Card>
        <Card title={t("OpenID Connect information")}>
          <Facts
            items={[
              [t("Sign-in provider"), user.oidc_issuer ? <Wrap><Data>{user.oidc_issuer}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
              [t("Subject (sub)"), user.oidc_sub ? <Wrap><Data>{user.oidc_sub}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
              [t("Authentication method"), <Badge tone="info">{t("Provider")}</Badge>],
              [t("How the account was made"), <Wrap><Data>{user.auth_provider}</Data></Wrap>],
            ]}
          />
          <p className="muted">
            {t("The issuer and the subject identify this person across sign-in sessions.")}
          </p>
        </Card>
      </Grid>
      <Card title={t("Activity")}>
        <Grid min={10}>
          <StatTile label={t("Projects")} value={<Num value={project_count} />} />
          <StatTile label={t("Time entries")} value={<Num value={time_entry_count} />} />
          <StatTile label={t("Tasks created")} value={<Num value={task_count} />} />
          <StatTile
            label={t("Active timer")}
            tone={has_active_timer ? "good" : "neutral"}
            value={<Badge tone={has_active_timer ? "good" : "neutral"}>{has_active_timer ? t("Running") : t("None")}</Badge>}
          />
        </Grid>
      </Card>
    </Stack>
  );
}
