import { useQuery } from "@tanstack/react-query";
import { api, Card, Data, DateText, ErrorBox, Loading, PageHead, Stack, t } from "../../kit";
import { PortalNav, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { DocumentsReply } from "./types/index.ts";

function sizeText(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / 1024).toFixed(1)} KB`;
}

export default function PortalDocuments() {
  const query = useQuery({ queryKey: ["portal", "documents"], queryFn: () => api.get<DocumentsReply>(`${portalApi}/documents`) });
  useLive("client.attachment.", () => void query.refetch());
  useLive("project.attachment.", () => void query.refetch());
  const documents = query.data?.documents ?? [];
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Documents")} sub={t("View and download project documents")} back={{ to: "/client-portal", label: t("Dashboard") }} />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && documents.length === 0 && (
        <Card><p className="muted">{t("No documents have been shared with you yet. Documents will appear here once they are uploaded and made visible to clients.")}</p></Card>
      )}
      {documents.length > 0 && (
        <Card title={t("Documents")}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("File")}</th>
                  <th scope="col">{t("Project")}</th>
                  <th scope="col">{t("Uploaded")}</th>
                  <th scope="col" className="end">{t("Size")}</th>
                  <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                </tr>
              </thead>
              <tbody>
                {documents.map((doc) => (
                  <tr key={`${doc.type}-${doc.id}`}>
                    <td data-label={t("File")}><Data>{doc.original_filename}</Data></td>
                    <td data-label={t("Project")}>{doc.type === "project" ? <Data>{doc.project_name ?? ""}</Data> : t("Client Document")}</td>
                    <td data-label={t("Uploaded")}><DateText value={doc.uploaded_at} /></td>
                    <td data-label={t("Size")} className="end" data-raw="">{sizeText(doc.file_size)}</td>
                    <td data-label={t("Actions")}>
                      <a className="btn small" href={`${portalApi}/documents/${doc.id}/download?type=${doc.type}`} download>{t("Download")}</a>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Card>
      )}
    </Stack>
  );
}
