import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, PageHead, t, useMe, useToast } from "../../kit";
import { Form } from "../../kit/form.tsx";

export default function ChangePassword() {
  const me = useMe();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const user = me.user;
  const forced = user.password_change_required === true;
  const save = async (values: Record<string, unknown>) => {
    await api.post("/api/v1/auth/change-password", values);
    await client.invalidateQueries({ queryKey: ["me"] });
    toast(t("Password changed successfully. You can now continue."));
    await navigate(forced ? "/" : "/profile");
  };
  return (
    <>
      <PageHead
        title={t("Change Password")}
        sub={forced ? t("You must change your password before continuing.") : t("Update your password.")}
        back={forced ? undefined : { to: "/profile", label: t("My Profile") }}
      />
      <Card>
        {user.auth_provider && user.auth_provider !== "local" ? (
          <p>{t("Password cannot be changed here for your account.")}</p>
        ) : (
          <Form
            values={{ remember: false }}
            fields={[
              ...(user.has_password !== false
                ? [{ name: "current_password", label: t("Current Password"), type: "password" as const, required: true, autoComplete: "current-password" }]
                : []),
              { name: "new_password", label: t("New Password"), type: "password", required: true, autoComplete: "new-password", help: t("Password must be at least 8 characters long.") },
              { name: "confirm_password", label: t("Confirm New Password"), type: "password", required: true, autoComplete: "new-password" },
            ]}
            submitLabel={t("Change Password")}
            cancelLabel={forced ? undefined : t("Cancel")}
            onCancel={forced ? undefined : () => void navigate("/profile")}
            onSubmit={save}
          />
        )}
      </Card>
    </>
  );
}
