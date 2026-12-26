import { useQuery } from "@tanstack/react-query";
import { api, Avatar, Badge, Card, Data, DateText, ErrorBox, Facts, LinkButton, Loading, PageHead, Stack, t } from "../../kit";
import { RoleBadges, StatusBadge } from "./parts.tsx";
import type { ProfileView } from "./types/index.ts";

export default function Profile() {
  const profile = useQuery({ queryKey: ["profile"], queryFn: () => api.get<ProfileView>("/api/v1/profile") });
  return (
    <Stack gap="large">
      <PageHead
        title={t("My Profile")}
        sub={t("Your account and how you sign in")}
        actions={
          <>
            <LinkButton to="/profile/edit" variant="primary">{t("Edit Profile")}</LinkButton>
            <LinkButton to="/settings/profile">{t("Profile and preferences")}</LinkButton>
          </>
        }
      />
      <ErrorBox error={profile.error} retry={() => void profile.refetch()} />
      {profile.isPending && <Loading />}
      {profile.data && (
        <>
          <Card>
            <div className="row">
              <Avatar name={profile.data.full_name ?? profile.data.username} src={profile.data.avatar_url} size={80} />
              <div>
                <h2><Data>{profile.data.full_name ?? profile.data.username}</Data></h2>
                {profile.data.email && <p className="muted"><Data>{profile.data.email}</Data></p>}
                <RoleBadges roles={profile.data.roles} />
              </div>
            </div>
          </Card>
          <Card title={t("Account")}>
            <Facts items={[
              [t("Username"), <Data>{profile.data.username}</Data>],
              [t("Role"), <Data>{profile.data.primary_role_name}</Data>],
              [t("Member since"), <DateText value={profile.data.created_at} />],
              [t("Last sign-in"), <DateText value={profile.data.last_login} />],
              [t("Status"), <StatusBadge status={profile.data.status} />],
              [t("Hours logged"), <Data>{profile.data.total_hours}</Data>],
              [t("Two-factor sign-in"), <Badge tone={profile.data.two_factor_enabled ? "good" : "neutral"}>{profile.data.two_factor_enabled ? t("On") : t("Off")}</Badge>],
            ]} />
          </Card>
          <Card title={t("Security and sign-in")}>
            <div className="row">
              <LinkButton to="/change-password">{t("Change Password")}</LinkButton>
              <LinkButton to="/profile/2fa">{t("Two-factor authentication")}</LinkButton>
              <LinkButton to="/profile/edit">{t("Edit Profile")}</LinkButton>
            </div>
          </Card>
        </>
      )}
    </Stack>
  );
}
