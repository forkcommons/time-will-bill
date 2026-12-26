import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api, ApiError, Avatar, Button, Card, Data, ErrorBox, Form, LANGUAGES, LinkButton, Loading, PageHead, Stack, t, useToast, type Values,
} from "../../kit";
import type { ProfileView } from "./types/index.ts";

export default function ProfileEdit() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const profile = useQuery({ queryKey: ["profile"], queryFn: () => api.get<ProfileView>("/api/v1/profile") });
  const refresh = async () => {
    await Promise.all([client.invalidateQueries({ queryKey: ["profile"] }), client.invalidateQueries({ queryKey: ["me"] })]);
  };
  const upload = async (values: Values) => {
    const file = values.avatar;
    if (!(file instanceof File)) {
      const text = t("Choose an image file.");
      throw new ApiError(400, text, "", { avatar: text });
    }
    const form = new FormData();
    form.append("avatar", file);
    await api.post("/api/v1/profile/avatar", form);
    await refresh();
    toast(t("Profile picture saved"));
  };
  const save = async (values: Values) => {
    await api.put("/api/v1/profile", values);
    await refresh();
    toast(t("Profile updated successfully"));
    await navigate("/profile");
  };
  const removePicture = async () => {
    try {
      await api.del("/api/v1/profile/avatar");
      await refresh();
      toast(t("Avatar removed"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead title={t("Edit Profile")} back={{ to: "/profile", label: t("My Profile") }} />
      <ErrorBox error={profile.error} retry={() => void profile.refetch()} />
      {profile.isPending && <Loading />}
      {profile.data && (
        <>
          <Card title={t("Profile picture")}>
            <div className="row">
              <Avatar name={profile.data.full_name ?? profile.data.username} src={profile.data.avatar_url} size={72} />
              {profile.data.avatar_url && (
                <Button variant="danger" onClick={() => void removePicture()}>{t("Remove current picture")}</Button>
              )}
            </div>
            <Form
              fields={[{
                name: "avatar",
                label: t("Profile picture"),
                type: "file",
                accept: "image/png,image/jpeg,image/gif,image/webp",
                current: profile.data.avatar_url ?? undefined,
                help: t("PNG, JPG, GIF, or WEBP up to 5MB."),
              }]}
              submitLabel={t("Upload picture")}
              onSubmit={upload}
            />
          </Card>
          <Card title={t("Person")}>
            <p className="muted">{t("Username")}: <Data>{profile.data.username}</Data></p>
            <Form
              values={{
                full_name: profile.data.full_name ?? "",
                preferred_language: profile.data.preferred_language ?? "",
                password: "",
                password_confirm: "",
              }}
              fields={[
                { name: "full_name", label: t("Full Name"), type: "text", autoComplete: "name" },
                {
                  name: "preferred_language",
                  label: t("Language"),
                  type: "choice",
                  placeholder: t("Office default"),
                  options: Object.entries(LANGUAGES).map(([code, label]) => ({ value: code, label })),
                },
                ...(profile.data.auth_provider === "local"
                  ? [
                      { name: "password", label: t("New Password"), type: "password" as const, autoComplete: "new-password", placeholder: t("Leave blank to keep current password"), help: t("At least 8 characters.") },
                      { name: "password_confirm", label: t("Confirm New Password"), type: "password" as const, autoComplete: "new-password" },
                    ]
                  : []),
              ]}
              submitLabel={t("Save Changes")}
              cancelLabel={t("Cancel")}
              onCancel={() => void navigate("/profile")}
              onSubmit={save}
            />
          </Card>
          <Card title={t("Security")}>
            <p className="muted">{t("Manage two-factor authentication for your account.")}</p>
            <div className="row">
              <LinkButton to="/profile/2fa">{t("Two-factor authentication")}</LinkButton>
              <LinkButton to="/change-password">{t("Change Password")}</LinkButton>
            </div>
          </Card>
        </>
      )}
    </Stack>
  );
}
