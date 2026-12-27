import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api, ApiError, Button, Card, Data, ErrorBox, Form, LinkButton, Loading, PageHead, Stack, t, useToast, type Field, type Values,
} from "../../kit";
import type { WizardView } from "./types/index.ts";

const apiBase = "/api/v1/peppol/setup-wizard";

function labelForPreset(preset: string): string {
  if (preset === "peppyrus") return "peppyrus";
  if (preset === "getpeppr") return "getpeppr";
  if (preset === "letspeppol") return "letspeppol";
  if (preset === "generic_custom") return "generic";
  return "e-invoice.be";
}

function presetFromProvider(provider: string): string {
  const p = provider.trim().toLowerCase();
  if (p === "einvoice" || p === "e-invoice" || p === "e-invoice.be" || p === "einvoice.be") return "einvoice";
  if (p === "peppyrus") return "peppyrus";
  if (p === "getpeppr") return "getpeppr";
  if (p === "letspeppol" || p === "lets-peppol") return "letspeppol";
  return "generic_custom";
}

/** Where the program answers its own built-in Peppol bridge. */
function defaultBridgeBase(): string {
  return `${window.location.origin}/api/v1/peppol-bridge`;
}

function stripSend(url: string): string {
  const trimmed = url.trim().replace(/\/+$/, "");
  return trimmed.toLowerCase().endsWith("/send") ? trimmed.slice(0, -"/send".length) : trimmed;
}

export default function Setup() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({ queryKey: ["einvoice-setup"], queryFn: () => api.get<WizardView>(apiBase) });
  const [values, setValues] = useState<Values>({});
  const [checking, setChecking] = useState(false);
  const [check, setCheck] = useState<{ ok: boolean; text: string } | null>(null);
  const [sendResult, setSendResult] = useState<{ ok: boolean; text: string } | null>(null);
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const view = query.data;
  const initialPreset = presetFromProvider(view.settings.peppol_provider);
  const initial: Values = {
    bridge_preset: initialPreset,
    bridge_base_url: stripSend(view.settings.peppol_access_point_url) || defaultBridgeBase(),
    bridge_token: "",
    provider_label: labelForPreset(initialPreset),
    sender_endpoint_id: view.settings.peppol_sender_endpoint_id,
    sender_scheme_id: view.settings.peppol_sender_scheme_id,
    sender_country: view.settings.peppol_sender_country,
  };
  const current = { ...initial, ...values };

  const fields: Field[] = [
    {
      name: "bridge_preset",
      label: t("Provider preset (bridge)"),
      type: "choice",
      required: true,
      help: t("This selection changes the suggested provider label below."),
      options: [
        { value: "einvoice", label: t("e-invoice.be") },
        { value: "peppyrus", label: t("Peppyrus") },
        { value: "getpeppr", label: t("getpeppr") },
        { value: "letspeppol", label: t("Let’s Peppol (Belgium)") },
        { value: "generic_custom", label: t("Generic forward address") },
      ],
    },
    { name: "bridge_token", label: t("Bridge auth token (recommended)"), type: "password", help: t("Leave empty to keep the saved token.") },
    { name: "bridge_base_url", label: t("Bridge base URL (from Time Will Bill container)"), type: "text", required: true, placeholder: t("https://office.example.test/api/v1/peppol-bridge") },
    { name: "provider_label", label: t("Provider label (stored for audit)"), type: "text" },
    { name: "sender_endpoint_id", label: t("Sender Endpoint ID"), type: "text", required: true, placeholder: t("e.g. 0208:BE0123456789") },
    { name: "sender_scheme_id", label: t("Sender Scheme ID"), type: "text", required: true, placeholder: t("e.g. 0208") },
    { name: "sender_country", label: t("Sender Country (optional)"), type: "text", maxLength: 2, placeholder: t("BE") },
  ];

  const checkBridge = async () => {
    setChecking(true);
    setCheck(null);
    try {
      const reply = await api.post<{ ok: boolean; error?: string; health?: { provider?: string } }>(`${apiBase}/check-bridge`, {
        bridge_base_url: current.bridge_base_url,
        bridge_token: current.bridge_token,
      });
      setCheck({ ok: true, text: t("Bridge OK ({provider})", { provider: reply.health?.provider ?? t("unknown") }) });
    } catch (e) {
      setCheck({ ok: false, text: e instanceof Error ? e.message : t("Bridge check failed") });
    } finally {
      setChecking(false);
    }
  };

  const save = async (next: Values) => {
    const preset = String(next.bridge_preset ?? "generic_custom");
    const label = String(next.provider_label ?? "").trim() || labelForPreset(preset);
    const reply = await api.post<{ ok: boolean; error?: string; peppol_access_point_url?: string }>(`${apiBase}/apply`, {
      bridge_base_url: next.bridge_base_url,
      bridge_token: next.bridge_token,
      provider_label: label,
      sender_endpoint_id: next.sender_endpoint_id,
      sender_scheme_id: next.sender_scheme_id,
      sender_country: next.sender_country,
    });
    if (!reply.ok) throw new ApiError(400, reply.error ?? t("Save failed"));
    toast(t("Saved. Access Point URL = {url}", { url: reply.peppol_access_point_url ?? "" }));
    await Promise.all([
      client.invalidateQueries({ queryKey: ["einvoice-setup"] }),
      client.invalidateQueries({ queryKey: ["settings", "einvoice"] }),
      client.invalidateQueries({ queryKey: ["settings", "einvoice_bridge"] }),
    ]);
  };

  const sendTest = async (next: Values) => {
    setSendResult(null);
    const invoiceId = Number(next.invoice_id);
    if (!invoiceId) {
      setSendResult({ ok: false, text: t("Select an invoice first") });
      return;
    }
    try {
      await api.post(`${apiBase}/send-test`, { invoice_id: invoiceId });
      setSendResult({ ok: true, text: t("Invoice sent via Peppol") });
    } catch (e) {
      const detail = e instanceof ApiError ? ((e.data as { detail?: string } | null)?.detail ?? "") : "";
      setSendResult({ ok: false, text: detail || (e instanceof Error ? e.message : t("Send failed")) });
    }
  };

  const invoiceOptions = view.invoices.map((inv) => ({
    value: String(inv.id),
    label: `${inv.number} — ${inv.client_name} (${inv.status})`,
  }));

  return (
    <Stack gap="large">
      <PageHead
        title={t("Peppol Setup Wizard")}
        sub={t("Connect the built-in Peppol bridge and test end-to-end sending.")}
        back={{ to: "/einvoice", label: t("E-invoices") }}
        actions={<LinkButton to="/settings/einvoice_bridge">{t("Provider keys and PDF options")}</LinkButton>}
      />
      <Card title={t("1) The built-in bridge")}>
        <p className="muted">
          {t("Time Will Bill sends UBL XML to the Peppol bridge. The bridge forwards it to your access point provider.")}
        </p>
        <p className="muted">
          {t("Choose the provider preset, its address and keys in Settings → Peppol bridge and PDF.")}
        </p>
      </Card>
      <Card title={t("2) Connect Time Will Bill to the bridge")}>
        <Stack>
          <Form
            key={String(current.bridge_preset)}
            fields={fields}
            values={current}
            onChange={(next) => {
              if (next.bridge_preset !== current.bridge_preset) {
                setValues({ ...next, provider_label: labelForPreset(String(next.bridge_preset ?? "")) });
              } else {
                setValues(next);
              }
            }}
            submitLabel={t("Save settings")}
            onSubmit={save}
          >
            <div className="row">
              <Button disabled={checking} onClick={() => void checkBridge()}>{t("Check bridge")}</Button>
            </div>
            {check && <p role="status" className={check.ok ? "muted" : "error-box"}>{check.text}</p>}
          </Form>
        </Stack>
      </Card>
      <Card title={t("3) Send a test invoice")}>
        <p className="muted">
          {t("Pick a recent invoice and attempt a real Peppol send using the current configuration. The invoice must have a linked client with peppol_endpoint_id and peppol_scheme_id in its custom fields.")}
        </p>
        {invoiceOptions.length === 0 ? (
          <p className="muted">{t("No invoices available")}</p>
        ) : (
          <Stack>
            <Form
              key={invoiceOptions.map((o) => o.value).join(",")}
              fields={[{
                name: "invoice_id",
                label: t("Invoice"),
                type: "choice",
                required: true,
                options: invoiceOptions,
              }]}
              values={{ invoice_id: invoiceOptions[0]?.value ?? "" }}
              submitLabel={t("Send test via Peppol")}
              onSubmit={sendTest}
            />
            {sendResult && <p role="status" className={sendResult.ok ? "muted" : "error-box"}>{sendResult.text}</p>}
          </Stack>
        )}
      </Card>
      <Card title={t("Current settings")}>
        <dl className="facts">
          <div><dt>{t("Peppol enabled")}</dt><dd>{view.settings.peppol_enabled ? t("Yes") : t("No")}</dd></div>
          <div><dt>{t("Access Point address")}</dt><dd><Data>{view.settings.peppol_access_point_url || "—"}</Data></dd></div>
          <div><dt>{t("Incoming documents")}</dt><dd>{view.settings.peppol_inbox_enabled ? t("On") : t("Off")}</dd></div>
        </dl>
      </Card>
    </Stack>
  );
}
