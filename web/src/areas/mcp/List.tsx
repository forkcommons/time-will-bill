import { useQuery } from "@tanstack/react-query";
import { api, Badge, Card, Data, DataTable, ErrorBox, Facts, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import type { McpInfo, ToolInfo } from "./types/index.ts";

const infoApi = "/api/v1/mcp/info";
const toolsApi = "/api/v1/mcp/tools";

export default function McpTools() {
  const info = useQuery({ queryKey: ["mcp", "info"], queryFn: () => api.get<McpInfo>(infoApi) });
  const address = info.data ? `${window.location.origin}${info.data.endpoint}` : "";

  return (
    <Stack gap="large">
      <PageHead
        title={t("AI Helper Tools (MCP)")}
        sub={t("Let an AI assistant read and change office data under the same rules as the API")}
        actions={<LinkButton to="/admin/api-tokens" variant="primary">{t("Manage API Tokens")}</LinkButton>}
      />
      <ErrorBox error={info.error} />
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
