import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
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
  type Values,
} from "../../kit";
import { aiFields } from "./fields.ts";
import type { TestReply } from "./types/index.ts";

const settingsApi = "/api/v1/settings/ai";

export default function AiSettings() {
  const client = useQueryClient();
  const toast = useToast();
  const values = useQuery({ queryKey: ["settings", "ai"], queryFn: () => api.get<Values>(settingsApi) });
  const [testing, setTesting] = useState(false);
  const [tested, setTested] = useState<TestReply | null>(null);
  const [testError, setTestError] = useState<unknown>(null);

  if (values.isPending) return <Loading />;
  if (values.error && !values.data) {
    return <ErrorBox error={values.error} retry={() => void values.refetch()} />;
  }
  const current = {
    ...values.data,
    ai_provider: values.data?.ai_provider === "" || values.data?.ai_provider === undefined ? "ollama" : values.data.ai_provider,
  };

  const test = async () => {
    setTesting(true);
    setTestError(null);
    setTested(null);
    try {
      setTested(await api.post<TestReply>("/api/ai/test"));
    } catch (error) {
      setTestError(error);
    } finally {
      setTesting(false);
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("AI Helper")}
        sub={t("Choose the AI service, the model and the key. Off until you turn it on.")}
        back={{ to: "/settings", label: t("Your settings") }}
      />
      <Card title={t("What leaves this computer")}>
        <Stack gap="small">
          <p>{t("The AI helper sends your question and the context shown on the AI screen (recent time entries, assigned tasks and projects) to the service you choose here.")}</p>
          <p>{t("Ollama on this computer: nothing leaves this computer.")}</p>
          <p>{t("A hosted service (OpenAI, Anthropic, Gemini, OrcaRouter, Atlas Cloud, LiteLLM or a custom address): your question and context go to that service.")}</p>
          <p>{t("When you read a receipt, its text or picture also goes to the chosen service.")}</p>
          <p>{t("The API key is stored sealed in this program and is never sent back to a screen.")}</p>
        </Stack>
      </Card>
      <Card>
        <Form
          fields={aiFields()}
          values={current}
          submitLabel={t("Save AI Settings")}
          onClearSecret={async (name) => {
            await api.put(settingsApi, { [name]: null });
            await Promise.all([
              client.invalidateQueries({ queryKey: ["settings", "ai"] }),
              client.invalidateQueries({ queryKey: ["me"] }),
            ]);
            toast(t("Cleared"));
          }}
          onSubmit={async (next) => {
            await api.put(settingsApi, next);
            await Promise.all([
              client.invalidateQueries({ queryKey: ["settings", "ai"] }),
              client.invalidateQueries({ queryKey: ["me"] }),
            ]);
            toast(t("Saved"));
          }}
        />
      </Card>
      <Card title={t("Addresses in your own network")}>
        <Stack gap="small">
          <p>{t("The switch for addresses in your own computer or office network is on the Network access page, with the other administrator settings.")}</p>
          <div>
            <LinkButton to="/settings/network">{t("Network access")}</LinkButton>
          </div>
        </Stack>
      </Card>
      <Card title={t("Test the connection")}>
        <Stack>
          <p>{t("Ask the chosen service for a short answer. Save the settings first.")}</p>
          <div>
            <Button disabled={testing} onClick={() => void test()}>
              {testing ? t("Testing...") : t("Test AI connection")}
            </Button>
          </div>
          {testError !== null && <ErrorBox error={testError} />}
          {tested && (
            <p role="status">
              {t("The AI service answered:")} <Data>{tested.reply}</Data>
              {tested.provider.model ? (
                <>
                  {" "}
                  <span className="muted">
                    (<Data>{tested.provider.provider}</Data> · <Data>{tested.provider.model}</Data>)
                  </span>
                </>
              ) : null}
            </p>
          )}
        </Stack>
      </Card>
    </Stack>
  );
}
