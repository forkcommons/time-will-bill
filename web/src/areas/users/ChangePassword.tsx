import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, t, useToast } from "../../kit";
import type { ProfileView } from "./types/index.ts";

export default function ChangePassword() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const profile = useQuery({ queryKey: ["profile"], queryFn: () => api.get<ProfileView>("/api/v1/profile") });
  const save = async (values: Record<string, unknown>) => {
    await api.post("/api/v1/auth/change-password", values);
    await Promise.all([client.invalidateQueries({ queryKey: ["me"] }), client.invalidateQueries({ queryKey: ["profile"] })]);
    toast(t("Password changed successfully. You can now continue."));
    await navigate("/profile");
  };
  return (
    <>
      <PageHead
        title={t("Change Password")}
        sub={profile.data?.password_change_required ? t("You must change your password before continuing.") : t("Update your password.")}
        back={{ to: "/profile", label: t("My Profile") }}
      />
      <ErrorBox error={profile.error} retry={() => void profile.refetch()} />
      {profile.isPending && <Loading />}
      {profile.data && (
        <Card>
          {profile.data.auth_provider !== "local" ? (
            <p>{t("Password cannot be changed here for your account.")}</p>
          ) : (
            <Form
              values={{ remember: false }}
              fields={[
                ...(profile.data.has_password
                  ? [{ name: "current_password", label: t("Current Password"), type: "password" as const, required: true, autoComplete: "current-password" }]
                  : []),
                { name: "new_password", label: t("New Password"), type: "password", required: true, autoComplete: "new-password", help: t("Password must be at least 8 characters long.") },
                { name: "confirm_password", label: t("Confirm New Password"), type: "password", required: true, autoComplete: "new-password" },
              ]}
              submitLabel={t("Change Password")}
              cancelLabel={t("Cancel")}
              onCancel={() => void navigate("/profile")}
              onSubmit={save}
            />
          )}
        </Card>
      )}
    </>
  );
}
