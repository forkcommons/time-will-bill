import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import type { EnvConfigOutput, OidcWizardConfig, OidcWizardTestResult, WizardValidation } from "./types/index.ts";
import { ConfigOutput, FieldErrors, MetadataBlock, oidcFields, ssoApi , useNoneConfirm, Wrap } from "./parts.tsx";

const STEPS = [
  "Basic configuration",
  "Test connection",
  "Claim mapping",
  "Advanced settings",
  "Generate configuration",
];

const basicNames = ["auth_method", "oidc_issuer", "oidc_client_id", "oidc_client_secret"];
const claimNames = [
  "oidc_username_claim",
  "oidc_email_claim",
  "oidc_full_name_claim",
  "oidc_groups_claim",
  "oidc_admin_group",
  "oidc_admin_emails",
];
const advanceNames = ["oidc_scopes", "oidc_redirect_uri", "oidc_post_logout_redirect_uri"];

function toValues(config: OidcWizardConfig): Values {
  return {
    auth_method: config.auth_method,
    oidc_issuer: config.issuer,
    oidc_client_id: config.client_id,
    oidc_client_secret: "",
    oidc_scopes: config.scopes,
    oidc_username_claim: config.username_claim,
    oidc_email_claim: config.email_claim,
    oidc_full_name_claim: config.full_name_claim,
    oidc_groups_claim: config.groups_claim,
    oidc_admin_group: config.admin_group,
    oidc_admin_emails: config.admin_emails,
    oidc_redirect_uri: config.redirect_uri,
    oidc_post_logout_redirect_uri: config.post_logout_redirect,
  };
}

export default function OidcWizard() {
  const client = useQueryClient();
  const toast = useToast();
  const none = useNoneConfirm();
  const [step, setStep] = useState(0);
  const [values, setValues] = useState<Values>({});
  const [tested, setTested] = useState<OidcWizardTestResult | null>(null);
  const [errors, setErrors] = useState<WizardValidation | null>(null);
  const [output, setOutput] = useState<EnvConfigOutput | null>(null);
  const query = useQuery({ queryKey: ["sso", "oidc", "wizard"], queryFn: () => api.get<OidcWizardConfig>(`${ssoApi}/oidc/wizard`) });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const current = { ...toValues(query.data), ...values };
  const allFields = oidcFields();
  const stepFields = (names: string[]): Field[] => allFields.filter((field) => names.includes(field.name));
  const save = async (input: Values) => {
    if (input.auth_method !== undefined && !(await none.ask(current.auth_method, input.auth_method))) return false;
    await api.put("/api/v1/settings/sso_oidc", input);
    const merged: Values = { ...current, ...input };
    if (!input.oidc_client_secret) merged.oidc_client_secret = current.oidc_client_secret ?? "";
    setValues(merged);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["sso"] }),
      client.invalidateQueries({ queryKey: ["me"] }),
    ]);
    toast(t("Saved"));
    return true;
  };
  const validate = async (input: Values) => {
    try {
      const result = await api.post<WizardValidation>(`${ssoApi}/oidc/wizard/validate-config`, {
        issuer: input.oidc_issuer ?? "",
        client_id: input.oidc_client_id ?? "",
        client_secret: input.oidc_client_secret ?? "",
        auth_method: input.auth_method ?? "",
        redirect_uri: input.oidc_redirect_uri ?? "",
      });
      setErrors(result);
      return result.valid;
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
      return false;
    }
  };
  const testConnection = async () => {
    try {
      setTested(await api.post<OidcWizardTestResult>(`${ssoApi}/oidc/wizard/test-connection`, { issuer: current.oidc_issuer ?? "" }));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  const generate = async () => {
    try {
      setOutput(
        await api.post<EnvConfigOutput>(`${ssoApi}/oidc/wizard/generate-config`, {
          auth_method: current.auth_method ?? "oidc",
          issuer: current.oidc_issuer ?? "",
          client_id: current.oidc_client_id ?? "",
          client_secret: current.oidc_client_secret ?? "",
          redirect_uri: current.oidc_redirect_uri ?? "",
          scopes: current.oidc_scopes ?? "",
          username_claim: current.oidc_username_claim ?? "",
          email_claim: current.oidc_email_claim ?? "",
          full_name_claim: current.oidc_full_name_claim ?? "",
          groups_claim: current.oidc_groups_claim ?? "",
          admin_group: current.oidc_admin_group ?? "",
          admin_emails: current.oidc_admin_emails ?? "",
          post_logout_redirect: current.oidc_post_logout_redirect_uri ?? "",
        }),
      );
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("OpenID Connect setup wizard")}
        sub={t("Step {step} of {count}: {name}", {
          step: step + 1,
          count: STEPS.length,
          name: t(STEPS[step] ?? ""),
        })}
        back={{ to: "/admin/sso/oidc", label: t("OpenID Connect") }}
        actions={<LinkButton to="/admin/sso/oidc">{t("Cancel")}</LinkButton>}
      />
      <Card title={t(STEPS[step] ?? "")}>
        {step === 0 && (
          <Form
            fields={stepFields(basicNames)}
            values={current}
            submitLabel={t("Next")}
            onSubmit={async (input) => {
              const ok = await validate({ ...current, ...input });
              if (!ok) return;
              if (!(await save(input))) return;
              setStep(1);
            }}
          >
            <p className="muted">
              {t("Enter the provider address and the client values from your identity provider. The client secret is stored sealed and is never shown again.")}
            </p>
            {errors && !errors.valid && <FieldErrors errors={errors.errors} />}
          </Form>
        )}
        {step === 1 && (
          <Stack>
            <p className="muted">
              {t('Press "Test Connection" to check the name lookup and the provider description address.')}
            </p>
            <div>
              <Button variant="primary" onClick={() => void testConnection()}>
                {t("Test Connection")}
              </Button>
            </div>
            {tested && (
              <Stack>
                <p>
                  <Badge tone={tested.success ? "good" : "bad"}>
                    {tested.success ? t("Connected") : t("Failed")}
                  </Badge>{" "}
                  {tested.hostname ? <Wrap><Data>{tested.hostname}</Data></Wrap> : null}
                </p>
                {tested.error && (
                  <p>
                    <Wrap><Data>{tested.error}</Data></Wrap>
                  </p>
                )}
                {tested.metadata && <MetadataBlock metadata={tested.metadata} />}
              </Stack>
            )}
            <div>
              <Button onClick={() => setStep(0)}>{t("Previous")}</Button>{" "}
              <Button variant="primary" onClick={() => setStep(2)}>
                {t("Next")}
              </Button>
            </div>
          </Stack>
        )}
        {step === 2 && (
          <Form
            fields={stepFields(claimNames)}
            values={current}
            submitLabel={t("Next")}
            onSubmit={async (input) => {
              if (!(await save(input))) return;
              setStep(3);
            }}
            onCancel={() => setStep(1)}
            cancelLabel={t("Previous")}
          >
            <p className="muted">{t("Tell the program which claims of the provider hold the user name, e-mail address, name and groups.")}</p>
          </Form>
        )}
        {step === 3 && (
          <Form
            fields={stepFields(advanceNames)}
            values={current}
            submitLabel={t("Next")}
            onSubmit={async (input) => {
              if (!(await save(input))) return;
              setStep(4);
            }}
            onCancel={() => setStep(2)}
            cancelLabel={t("Previous")}
          >
            <p className="muted">{t("The scopes the program asks the provider for, and the callback address the provider calls.")}</p>
          </Form>
        )}
        {step === 4 && (
          <Stack>
            <p className="muted">
              {t('Press "Generate Configuration" to make environment variable lines from the values you entered.')}
            </p>
            <div>
              <Button variant="primary" onClick={() => void generate()}>
                {t("Generate Configuration")}
              </Button>
            </div>
            {errors && (
              <Card title={t("Check the values")}>
                <FieldErrors errors={errors.errors} />
              </Card>
            )}
            {output && <ConfigOutput key={output.env_content} output={output} />}
            <div>
              <Button onClick={() => setStep(3)}>{t("Previous")}</Button>
            </div>
          </Stack>
        )}
      </Card>
      {none.dialog}
    </Stack>
  );
}
