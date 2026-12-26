import type { Field } from "../../kit/form.ts";
import { t } from "../../kit/t.ts";

const choices = (pairs: [string, string][]) => pairs.map(([value, label]) => ({ value, label: t(label) }));

/** The AI helper settings, as the office form shows them. */
export const aiFields = (): Field[] => [
  {
    name: "ai_enabled",
    label: t("AI helper"),
    type: "switch",
    help: t("Off until you turn it on."),
  },
  {
    name: "ai_provider",
    label: t("AI provider"),
    type: "choice",
    required: true,
    options: choices([
      ["ollama", "Ollama (local)"],
      ["openai", "OpenAI"],
      ["anthropic", "Anthropic"],
      ["gemini", "Google Gemini"],
      ["orcarouter", "OrcaRouter"],
      ["atlascloud", "Atlas Cloud"],
      ["litellm", "LiteLLM"],
      ["openai_compatible", "Custom OpenAI-compatible"],
    ]),
    help: t("Ollama runs a model on this computer. The other choices send the text to that service."),
  },
  {
    name: "ai_base_url",
    label: t("AI server address"),
    type: "text",
    placeholder: t("http://127.0.0.1:11434"),
    help: t("Leave empty for the usual address of the provider. Ollama on this computer uses http://127.0.0.1:11434."),
  },
  {
    name: "ai_model",
    label: t("AI model"),
    type: "text",
    placeholder: t("llama3.1"),
    help: t("For Ollama, use the name of a model you have pulled, for example llama3.1."),
  },
  {
    name: "ai_api_key",
    label: t("AI API key"),
    type: "password",
    autoComplete: "new-password",
    help: t("Only for hosted services. It is stored sealed and never shown again. Leave empty to keep the stored key."),
  },
  {
    name: "ai_routing_strategy",
    label: t("AI routing strategy"),
    type: "choice",
    options: choices([
      ["", "Provider default"],
      ["cost", "Lowest cost"],
      ["quality", "Best quality"],
      ["balanced", "Balanced"],
    ]),
    help: t("OrcaRouter only."),
  },
  {
    name: "ai_timeout_seconds",
    label: t("AI timeout in seconds"),
    type: "number",
    help: t("From 1 to 300 seconds."),
  },
  {
    name: "ai_context_limit",
    label: t("Context limit"),
    type: "number",
    help: t("How many recent time entries are sent with a question. From 5 to 200."),
  },
  {
    name: "ai_system_prompt",
    label: t("System prompt"),
    type: "textarea",
    help: t("Instructions for the model. Leave empty for the default."),
  },
  {
    name: "allow_private_addresses",
    label: t("Allow addresses in your own network"),
    type: "switch",
    help: t("Needed for Ollama on this computer (127.0.0.1)."),
  },
];
