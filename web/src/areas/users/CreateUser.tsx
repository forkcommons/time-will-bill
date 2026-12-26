import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, t, useToast, type Values } from "../../kit";
import { roleOptions, usersApi } from "./parts.tsx";
import type { RoleOption } from "./types/index.ts";

export default function CreateUser() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const roles = useQuery({
    queryKey: ["roles", "options"],
    queryFn: () => api.get<{ items: RoleOption[] }>("/api/v1/roles/options"),
  });
  const create = async (values: Values) => {
    await api.post(usersApi, values);
    await Promise.all([client.invalidateQueries({ queryKey: ["users"] }), client.invalidateQueries({ queryKey: ["roles"] })]);
    toast(t("User created successfully"));
    await navigate("/admin/users");
  };
  return (
    <>
      <PageHead title={t("Create User")} sub={t("Create a new person account")} back={{ to: "/admin/users", label: t("Users") }} />
      <Card>
        <ErrorBox error={roles.error} retry={() => void roles.refetch()} />
        {roles.isPending && <Loading />}
        {roles.data && (
          <Form
            values={{ role: "user", invite: false, force_password_change: false, is_active: true }}
            fields={[
              { name: "username", label: t("Username"), type: "text", required: true, autoComplete: "off", help: t("Letters, digits, dot, dash or underscore. It is made lowercase.") },
              { name: "full_name", label: t("Full name"), type: "text", autoComplete: "off" },
              { name: "email", label: t("Email address"), type: "text", autoComplete: "off", help: t("Needed for an invitation and for resetting the password.") },
              { name: "role", label: t("Role"), type: "choice", required: true, options: roleOptions(roles.data.items), help: t('The primary role of the person. More roles can be given under "Manage Roles & Permissions" later.') },
              { name: "invite", label: t("Send an invitation instead of a password"), type: "switch", help: t("The person gets an e-mail with a link to choose their own password.") },
              { name: "default_password", label: t("First password"), type: "password", required: true, autoComplete: "new-password", showIf: (v) => !v.invite, help: t("At least 8 characters. Give it to the person; they can choose their own password later.") },
              { name: "force_password_change", label: t("Require password change on first sign-in"), type: "switch", showIf: (v) => !v.invite },
              { name: "is_active", label: t("Active"), type: "switch" },
            ]}
            submitLabel={t("Save")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/admin/users")}
            onSubmit={create}
          />
        )}
      </Card>
    </>
  );
}
