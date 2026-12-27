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
import type { EnvConfigOutput, LdapWizardConfig, LdapTestResult, WizardValidation } from "./types/index.ts";
import { ConfigOutput, FieldErrors, ldapFields, ssoApi , useNoneConfirm, Wrap } from "./parts.tsx";

const STEPS = ["Server and TLS", "Bind account", "People and attributes", "Groups and sign-in method", "Test and generate"];

const serverNames = ["ldap_host", "ldap_port", "ldap_use_ssl", "ldap_use_tls", "ldap_timeout", "ldap_tls_ca_cert_file"];
const bindNames = ["ldap_bind_dn", "ldap_bind_password"];
const peopleNames = [
  "ldap_base_dn",
  "ldap_user_dn",
  "ldap_user_object_class",
  "ldap_user_login_attr",
  "ldap_user_email_attr",
  "ldap_user_fname_attr",
  "ldap_user_lname_attr",
];
const groupNames = [
  "ldap_group_dn",
  "ldap_group_object_class",
  "ldap_admin_group",
  "ldap_required_group",
  "auth_method",
];

function toValues(config: LdapWizardConfig): Values {
  return {
    auth_method: config.auth_method,
    ldap_host: config.ldap_host,
    ldap_port: config.ldap_port,
    ldap_use_ssl: config.ldap_use_ssl,
    ldap_use_tls: config.ldap_use_tls,
    ldap_bind_dn: config.ldap_bind_dn,
    ldap_bind_password: "",
    ldap_base_dn: config.ldap_base_dn,
    ldap_user_dn: config.ldap_user_dn,
    ldap_user_object_class: config.ldap_user_object_class,
    ldap_user_login_attr: config.ldap_user_login_attr,
    ldap_user_email_attr: config.ldap_user_email_attr,
    ldap_user_fname_attr: config.ldap_user_fname_attr,
    ldap_user_lname_attr: config.ldap_user_lname_attr,
    ldap_group_dn: config.ldap_group_dn,
    ldap_group_object_class: config.ldap_group_object_class,
    ldap_admin_group: config.ldap_admin_group,
    ldap_required_group: config.ldap_required_group,
    ldap_tls_ca_cert_file: config.ldap_tls_ca_cert_file,
    ldap_timeout: config.ldap_timeout,
  };
}

function payload(values: Values, includeAuth: boolean): Record<string, unknown> {
  return {
    AUTH_METHOD: values.auth_method ?? "ldap",
    LDAP_HOST: values.ldap_host ?? "",
    LDAP_PORT: values.ldap_port ?? 389,
    LDAP_USE_SSL: Boolean(values.ldap_use_ssl),
    LDAP_USE_TLS: Boolean(values.ldap_use_tls),
    LDAP_BIND_DN: values.ldap_bind_dn ?? "",
    LDAP_BIND_PASSWORD: values.ldap_bind_password ?? "",
    LDAP_BASE_DN: values.ldap_base_dn ?? "",
    LDAP_USER_DN: values.ldap_user_dn ?? "",
    LDAP_USER_OBJECT_CLASS: values.ldap_user_object_class ?? "",
    LDAP_USER_LOGIN_ATTR: values.ldap_user_login_attr ?? "",
    LDAP_USER_EMAIL_ATTR: values.ldap_user_email_attr ?? "",
    LDAP_USER_FNAME_ATTR: values.ldap_user_fname_attr ?? "",
    LDAP_USER_LNAME_ATTR: values.ldap_user_lname_attr ?? "",
    LDAP_GROUP_DN: values.ldap_group_dn ?? "",
    LDAP_GROUP_OBJECT_CLASS: values.ldap_group_object_class ?? "",
    LDAP_ADMIN_GROUP: values.ldap_admin_group ?? "",
    LDAP_REQUIRED_GROUP: values.ldap_required_group ?? "",
    LDAP_TLS_CA_CERT_FILE: values.ldap_tls_ca_cert_file ?? "",
    LDAP_TIMEOUT: values.ldap_timeout ?? 10,
    ...(includeAuth ? { auth_method: values.auth_method ?? "ldap" } : {}),
  };
}

export default function LdapWizard() {
  const client = useQueryClient();
  const toast = useToast();
  const none = useNoneConfirm();
  const [step, setStep] = useState(0);
  const [values, setValues] = useState<Values>({});
  const [result, setResult] = useState<LdapTestResult | null>(null);
  const [errors, setErrors] = useState<WizardValidation | null>(null);
  const [output, setOutput] = useState<EnvConfigOutput | null>(null);
  const query = useQuery({ queryKey: ["sso", "ldap", "wizard"], queryFn: () => api.get<LdapWizardConfig>(`${ssoApi}/ldap/wizard`) });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const current = { ...toValues(query.data), ...values };
  const allFields = ldapFields();
  const stepFields = (names: string[]): Field[] => allFields.filter((field) => names.includes(field.name));
  const save = async (input: Values) => {
    if (input.auth_method !== undefined && !(await none.ask(current.auth_method, input.auth_method))) return false;
    await api.put("/api/v1/settings/sso_ldap", input);
    setValues({ ...current, ...input });
    await Promise.all([
      client.invalidateQueries({ queryKey: ["sso"] }),
      client.invalidateQueries({ queryKey: ["me"] }),
    ]);
    toast(t("Saved"));
    return true;
  };
  const validate = async (input: Values) => {
    try {
      setErrors(await api.post<WizardValidation>(`${ssoApi}/ldap/wizard/validate-config`, payload({ ...current, ...input }, true)));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  const testConnection = async () => {
    try {
      setResult(await api.post<LdapTestResult>(`${ssoApi}/ldap/wizard/test-connection`, payload(current, false)));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  const generate = async () => {
    try {
      setOutput(await api.post<EnvConfigOutput>(`${ssoApi}/ldap/wizard/generate-config`, payload(current, false)));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("LDAP setup wizard")}
        sub={t("Step {step} of {count}: {name}", {
          step: step + 1,
          count: STEPS.length,
          name: t(STEPS[step] ?? ""),
        })}
        back={{ to: "/admin/sso/ldap", label: t("LDAP") }}
        actions={<LinkButton to="/admin/sso/ldap">{t("Cancel")}</LinkButton>}
      />
      <Card title={t(STEPS[step] ?? "")}>
        {step === 0 && (
          <Form
            fields={stepFields(serverNames)}
            values={current}
            submitLabel={t("Next")}
            onSubmit={async (input) => {
              if (!(await save(input))) return;
              setStep(1);
            }}
          >
            <p className="muted">{t("The address of your LDAP server and how it protects the connection.")}</p>
          </Form>
        )}
        {step === 1 && (
          <Form
            fields={stepFields(bindNames)}
            values={current}
            submitLabel={t("Next")}
            onSubmit={async (input) => {
              await validate(input);
              if (!(await save(input))) return;
              setStep(2);
            }}
            onCancel={() => setStep(0)}
            cancelLabel={t("Previous")}
          >
            <p className="muted">
              {t("The account the program uses to look up people. Enter its password again here to test or generate configuration.")}
            </p>
          </Form>
        )}
        {step === 2 && (
          <Form
            fields={stepFields(peopleNames)}
            values={current}
            submitLabel={t("Next")}
            onSubmit={async (input) => {
              if (!(await save(input))) return;
              setStep(3);
            }}
            onCancel={() => setStep(1)}
            cancelLabel={t("Previous")}
          >
            <p className="muted">{t("Where the people are in the directory and which attributes hold their data.")}</p>
          </Form>
        )}
        {step === 3 && (
          <Form
            fields={stepFields(groupNames)}
            values={current}
            submitLabel={t("Next")}
            onSubmit={async (input) => {
              await validate(input);
              if (!(await save(input))) return;
              setStep(4);
            }}
            onCancel={() => setStep(2)}
            cancelLabel={t("Previous")}
          >
            <p className="muted">
              {t('Use "Every sign-in method" only when local and OpenID Connect sign-in are also set up.')}
            </p>
          </Form>
        )}
        {step === 4 && (
          <Stack>
            <p className="muted">
              {t("Test the lookup account and the people search, then generate environment lines to copy into your deployment.")}
            </p>
            <div>
              <Button variant="primary" onClick={() => void testConnection()}>
                {t("Test connection")}
              </Button>{" "}
              <Button onClick={() => void generate()}>{t("Generate configuration")}</Button>
            </div>
            {result && (
              <Stack gap="small">
                <p>
                  <Badge tone={result.success ? "good" : "bad"}>{result.success ? t("Connected") : t("Failed")}</Badge>
                </p>
                <p>
                  <Wrap><Data>{result.message}</Data></Wrap>
                </p>
                {result.user_count !== null && <p>{t("People found: {count}", { count: result.user_count })}</p>}
              </Stack>
            )}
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
