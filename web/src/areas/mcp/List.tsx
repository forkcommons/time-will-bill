import { useEffect, useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DataTable,
  ErrorBox,
  Facts,
  LinkButton,
  PageHead,
  Row,
  Stack,
  t,
  useMe,
  type Page,
} from "../../kit";
import type { AgentAccessStatus, AgentAuditResponse, McpInfo, ToolInfo } from "./types/index.ts";

const infoApi = "/api/v1/mcp/info";
const toolsApi = "/api/v1/mcp/tools";
const policyApi = "/api/v1/agent-access/policy";
const auditApi = "/api/v1/agent-access/audit";

function PolicySwitch({
  id,
  label,
  description,
  checked,
  disabled,
  onToggle,
}: {
  id: string;
  label: string;
  description: string;
  checked: boolean;
  disabled: boolean;
  onToggle: (next: boolean) => void;
}) {
  return (
    <Row between>
      <div>
        <label htmlFor={id} style={{ fontWeight: 600 }}>
          {label}
        </label>
        <div style={{ opacity: 0.8, fontSize: "0.9rem" }}>{description}</div>
      </div>
      <button
        id={id}
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onToggle(!checked)}
        style={{
          minWidth: "48px",
          minHeight: "44px",
          padding: "0 14px",
          borderRadius: "999px",
          border: "1px solid currentColor",
          background: checked ? "var(--accent, #1b4d89)" : "transparent",
          color: checked ? "#fff" : "inherit",
          cursor: disabled ? "not-allowed" : "pointer",
          fontWeight: 600,
        }}
      >
        {checked ? t("On") : t("Off")}
      </button>
    </Row>
  );
}

export default function McpTools() {
  const me = useMe();
  const isAdmin = me.user.is_admin;
  const queryClient = useQueryClient();
  const info = useQuery({ queryKey: ["mcp", "info"], queryFn: () => api.get<McpInfo>(infoApi) });
  const policy = useQuery({
    queryKey: ["agent-access", "policy"],
    queryFn: () => api.get<AgentAccessStatus>(policyApi),
    enabled: isAdmin,
  });
  const audit = useQuery({
    queryKey: ["agent-access", "audit"],
    queryFn: () => api.get<AgentAuditResponse>(auditApi),
    enabled: isAdmin,
  });

  const [rateDraft, setRateDraft] = useState("60");
  const [rateError, setRateError] = useState<string | null>(null);
  const [saveMessage, setSaveMessage] = useState<string | null>(null);

  const serverRate = policy.data?.policy.rate_limit_per_minute;
  useEffect(() => {
    if (serverRate !== undefined) {
      setRateDraft(String(serverRate));
    }
  }, [serverRate]);

  const updatePolicy = useMutation({
    mutationFn: (patch: {
      public_agents_enabled?: boolean;
      ai_training_allowed?: boolean;
      delegated_agents_enabled?: boolean;
      rate_limit_per_minute?: number;
    }) => api.patch<AgentAccessStatus>(policyApi, patch),
    onSuccess: (updated, patch) => {
      queryClient.setQueryData(["agent-access", "policy"], updated);
      void queryClient.invalidateQueries({ queryKey: ["agent-access", "audit"] });
      setRateError(null);
      const envMap: Record<string, string> = {
        public_agents_enabled: "TWB_PUBLIC_AGENTS_ENABLED",
        ai_training_allowed: "TWB_AI_TRAINING_ALLOWED",
        delegated_agents_enabled: "TWB_DELEGATED_AGENTS_ENABLED",
        rate_limit_per_minute: "TWB_AGENT_RATE_LIMIT_PER_MINUTE",
      };
      const blocked = Object.keys(patch).filter((k) =>
        updated.env_overrides.includes(envMap[k] ?? ""),
      );
      if (blocked.length > 0) {
        setSaveMessage(t("Saved, but an environment variable currently overrides this setting."));
      } else {
        setSaveMessage(t("Agent access settings saved."));
      }
    },
    onError: () => {
      setSaveMessage(null);
    },
  });

  const address = info.data ? `${window.location.origin}${info.data.endpoint}` : "";
  const effective = policy.data?.policy;
  const overrides = policy.data?.env_overrides ?? [];
  const publicOverridden = overrides.includes("TWB_PUBLIC_AGENTS_ENABLED");
  const trainOverridden = overrides.includes("TWB_AI_TRAINING_ALLOWED");
  const delegatedOverridden = overrides.includes("TWB_DELEGATED_AGENTS_ENABLED");
  const rateOverridden = overrides.includes("TWB_AGENT_RATE_LIMIT_PER_MINUTE");

  const submitRate = (event: FormEvent) => {
    event.preventDefault();
    setSaveMessage(null);
    const parsed = Number(rateDraft.trim());
    if (!Number.isInteger(parsed) || parsed < 1 || parsed > 600) {
      setRateError(t("Enter a whole number between 1 and 600."));
      return;
    }
    setRateError(null);
    updatePolicy.mutate({ rate_limit_per_minute: parsed });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("AI Helper Tools (MCP)")}
        sub={t("Let an AI assistant read and change office data under the same rules as the API")}
        actions={<LinkButton to="/admin/api-tokens" variant="primary">{t("Manage API Tokens")}</LinkButton>}
      />
      <ErrorBox error={info.error} />
      <ErrorBox error={policy.error} />
      <ErrorBox error={updatePolicy.error} />
      {!isAdmin && (
        <Card title={t("Agent Access Controls")}>
          <p>{t("Only a signed-in human administrator can view or change Agent Access settings and audit logs.")}</p>
        </Card>
      )}
      {isAdmin && policy.data && effective && (
        <Card title={t("Agent Access Controls")}>
          <Stack>
            <p>
              {t("Only a signed-in human administrator can change these settings. API keys can never enable delegated access or raise their own limits.")}
            </p>
            {overrides.length > 0 && (
              <Badge tone="warn">
                {`${t("Locked by environment variables:")} ${overrides.join(", ")}`}
              </Badge>
            )}
            {policy.data.corrupt_state_detected && (
              <Badge tone="bad">
                {t("The saved agent-access file could not be read. All switches failed closed until resolved.")}
              </Badge>
            )}
            <PolicySwitch
              id="switch-public-agents"
              label={t("Public agent discovery")}
              description={t("Allow live AI tools to read /llms.txt, /robots.txt, and /api/public/* metadata.")}
              checked={effective.public_agents_enabled}
              disabled={updatePolicy.isPending || publicOverridden}
              onToggle={(next) => {
                setSaveMessage(null);
                updatePolicy.mutate({ public_agents_enabled: next });
              }}
            />
            <PolicySwitch
              id="switch-ai-training"
              label={t("AI model training crawlers")}
              description={t("Set Content-Signal ai-train=yes in /robots.txt. Off by default.")}
              checked={effective.ai_training_allowed}
              disabled={updatePolicy.isPending || trainOverridden}
              onToggle={(next) => {
                setSaveMessage(null);
                updatePolicy.mutate({ ai_training_allowed: next });
              }}
            />
            <PolicySwitch
              id="switch-delegated-mcp"
              label={t("Delegated MCP agent access")}
              description={t("Allow scoped Bearer API keys to call the MCP server endpoint. Off by default.")}
              checked={effective.delegated_agents_enabled}
              disabled={updatePolicy.isPending || delegatedOverridden}
              onToggle={(next) => {
                setSaveMessage(null);
                updatePolicy.mutate({ delegated_agents_enabled: next });
              }}
            />
            <form onSubmit={submitRate} noValidate>
              <Row>
                <label htmlFor="agent-rate-limit">{t("MCP calls per minute (per key)")}</label>
                <input
                  id="agent-rate-limit"
                  type="number"
                  inputMode="numeric"
                  min={1}
                  max={600}
                  value={rateDraft}
                  disabled={updatePolicy.isPending || rateOverridden}
                  onChange={(e) => setRateDraft(e.target.value)}
                  aria-invalid={rateError ? true : undefined}
                  aria-describedby={rateError ? "agent-rate-limit-error" : undefined}
                  style={{ minHeight: "44px", width: "6rem", padding: "0 10px" }}
                />
                <Button type="submit" disabled={updatePolicy.isPending || rateOverridden}>
                  {t("Save limit")}
                </Button>
              </Row>
              {rateError && (
                <div id="agent-rate-limit-error" role="alert" style={{ marginTop: "6px" }}>
                  <Badge tone="bad">{rateError}</Badge>
                </div>
              )}
            </form>
            {saveMessage && (
              <div role="status">
                <Badge tone="good">{saveMessage}</Badge>
              </div>
            )}
            <Facts
              items={[
                [t("Content-Signal directive"), <Data>{policy.data.content_signal}</Data>],
                [t("Liveness pings (in memory)"), <Data>{String(policy.data.ping_count)}</Data>],
                [
                  t("Rejected probes"),
                  <Data>
                    {`disabled=${policy.data.rejected_summary.disabled}, unauthorized=${policy.data.rejected_summary.unauthorized}, rate_limited=${policy.data.rejected_summary.rate_limited}, forbidden=${policy.data.rejected_summary.forbidden}, bad_request=${policy.data.rejected_summary.bad_request}, payload_too_large=${policy.data.rejected_summary.payload_too_large}`}
                  </Data>,
                ],
              ]}
            />
          </Stack>
        </Card>
      )}
      {info.data && (
        <Card title={t("Connect")}>
          <Stack>
            <p>
              {t("Create an API key with the scopes your assistant needs. Then give the assistant the server address and the key.")}
            </p>
            <Facts
              items={[
                [t("Server address"), <Data>{address}</Data>],
                [t("Connection"), t("HTTP, with the API key in each request")],
                [t("Protocol versions"), <Data>{info.data.protocol_versions.join(", ")}</Data>],
                [t("Who the tools act as"), t("The person who owns the API key, with the scopes of that key")],
              ]}
            />
          </Stack>
        </Card>
      )}
      {isAdmin && (
        <Card title={t("Recent Agent Audit Log")}>
          <Row between>
            <p style={{ margin: 0 }}>
              {audit.data && audit.data.entries.length > 25
                ? `${t("Showing latest 25 of")} ${audit.data.entries.length}`
                : t("Authenticated API key, HTTP MCP, and stdio MCP calls.")}
            </p>
            <Button
              type="button"
              onClick={() => void queryClient.invalidateQueries({ queryKey: ["agent-access", "audit"] })}
            >
              {t("Refresh")}
            </Button>
          </Row>
          <ErrorBox error={audit.error} />
          {audit.data && audit.data.entries.length === 0 && (
            <p>{t("No authenticated agent calls have been recorded yet.")}</p>
          )}
          {audit.data && audit.data.entries.length > 0 && (
            <div style={{ overflowX: "auto" }}>
              <table style={{ width: "100%", borderCollapse: "collapse" }}>
                <thead>
                  <tr>
                    <th style={{ textAlign: "left", padding: "6px" }}>{t("Time")}</th>
                    <th style={{ textAlign: "left", padding: "6px" }}>{t("Key")}</th>
                    <th style={{ textAlign: "left", padding: "6px" }}>{t("Tool or path")}</th>
                    <th style={{ textAlign: "left", padding: "6px" }}>{t("Outcome")}</th>
                    <th style={{ textAlign: "left", padding: "6px" }}>{t("Status")}</th>
                  </tr>
                </thead>
                <tbody>
                  {audit.data.entries.slice(0, 25).map((entry, idx) => (
                    <tr key={`${entry.timestamp}-${entry.token_id}-${idx}`}>
                      <td style={{ padding: "6px" }}><Data>{entry.timestamp}</Data></td>
                      <td style={{ padding: "6px" }}><Data>{entry.token_name}</Data></td>
                      <td style={{ padding: "6px" }}><Data>{entry.path_or_tool}</Data></td>
                      <td style={{ padding: "6px" }}><Badge>{entry.outcome}</Badge></td>
                      <td style={{ padding: "6px" }}><Data>{String(entry.status_code)}</Data></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      )}
      <Card title={t("Tools")}>
        <DataTable<ToolInfo>
          id="mcp-tools"
          load={(params) => api.get<Page<ToolInfo>>(toolsApi, params)}
          rowKey={(tool) => tool.name}
          columns={[
            { id: "name", label: t("Tool"), sort: true, render: (tool) => <Data>{tool.name}</Data> },
            { id: "description", label: t("What it does"), sort: true, render: (tool) => <Data>{tool.description}</Data> },
            {
              id: "write",
              label: t("Changes data"),
              render: (tool) =>
                tool.write ? <Badge tone="warn">{t("Yes")}</Badge> : <Badge>{t("No")}</Badge>,
            },
            {
              id: "admin",
              label: t("Who may use it"),
              render: (tool) => (tool.admin ? t("Admins") : t("Everyone")),
            },
          ]}
          empty={{ title: t("No tools found"), text: t("Clear the search to see every tool") }}
        />
      </Card>
    </Stack>
  );
}
