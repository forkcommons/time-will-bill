import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Badge, Card, Data, ErrorBox, Hours, LinkButton, Loading, Num, PageHead, Stack, t } from "../../kit";
import { PortalNav, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { ProjectsReply } from "./types/index.ts";

export default function PortalProjects() {
  const query = useQuery({ queryKey: ["portal", "projects"], queryFn: () => api.get<ProjectsReply>(`${portalApi}/projects`) });
  useLive("project.", () => void query.refetch());
  const projects = query.data?.projects ?? [];
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Projects")} sub={t("Your projects and their hours")} back={{ to: "/client-portal", label: t("Dashboard") }} />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && projects.length === 0 && (
        <Card><p className="muted">{t("There are no projects available at this time. Projects will appear here once they are created and assigned to your account.")}</p></Card>
      )}
      {projects.length > 0 && (
        <Card title={t("Projects")}>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Project")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col" className="end">{t("Total Hours")}</th>
                  <th scope="col" className="end">{t("Time Entries")}</th>
                  <th scope="col"><span className="sr-only">{t("Actions")}</span></th>
                </tr>
              </thead>
              <tbody>
                {projects.map((project) => (
                  <tr key={project.id}>
                    <td data-label={t("Project")}>
                      <strong data-raw="">{project.name}</strong>
                      {project.description && <div className="muted" data-raw="">{project.description}</div>}
                    </td>
                    <td data-label={t("Status")}><Badge tone={project.status === "active" ? "good" : "neutral"}><Data>{project.status}</Data></Badge></td>
                    <td data-label={t("Total Hours")} className="end"><Hours hours={project.total_hours} /></td>
                    <td data-label={t("Time Entries")} className="end"><Num value={project.entry_count} /></td>
                    <td data-label={t("Actions")}>
                      <span className="row">
                        <LinkButton to={`/client-portal/time-entries?project_id=${project.id}`} small>{t("View Time Entries")}</LinkButton>
                        <Link to={`/client-portal/projects/${project.id}/comments`} className="btn small quiet">{t("Comments")}</Link>
                      </span>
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
