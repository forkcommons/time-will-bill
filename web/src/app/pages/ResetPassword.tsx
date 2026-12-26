import { useState } from "react";
import { useParams } from "react-router";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../kit/api.ts";
import { Form } from "../../kit/form.tsx";
import { t } from "../../kit/t.ts";
import { Card, ErrorBox, LinkButton, Loading } from "../../kit/ui.tsx";
import { useOfficeLanguage } from "../officeLanguage.ts";
import { Bare } from "./SignIn.tsx";

/** The page that a reset or invitation link opens; it works before sign-in. */
export default function ResetPassword() {
  const { token = "" } = useParams();
  const [done, setDone] = useState(false);
  const check = useQuery({
    queryKey: ["reset", token],
    queryFn: () => api.get<{ valid: boolean; username: string }>(`/api/v1/auth/reset/${encodeURIComponent(token)}`),
    retry: false,
  });
  const ready = useOfficeLanguage();
  if (!ready) return <Loading />;
  return (
    <Bare title={t("Choose a new password")}>
      <ErrorBox error={check.error} />
      {check.data && !done && (
        <Card>
          <p>{t("Enter a new password for your account.")}</p>
          <Form
            noGuard
            fields={[
              { name: "new_password", label: t("New password"), type: "password", required: true, autoComplete: "new-password", placeholder: t("At least 8 characters") },
              { name: "confirm_password", label: t("Confirm password"), type: "password", required: true, autoComplete: "new-password", placeholder: t("Repeat your new password") },
            ]}
            submitLabel={t("Update password")}
            onSubmit={async (values) => {
              await api.postOpen(`/api/v1/auth/reset/${encodeURIComponent(token)}`, values);
              setDone(true);
            }}
          />
        </Card>
      )}
      {done && (
        <Card>
          <p role="status">{t("Your password has been updated. You can now sign in.")}</p>
          <LinkButton to="/sign-in" variant="primary">{t("Sign in")}</LinkButton>
        </Card>
      )}
      {!check.data && !check.error && (
        <p className="muted">{t("Checking the link…")}</p>
      )}
    </Bare>
  );
}
