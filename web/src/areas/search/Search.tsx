// Search time entries: the old /search page, with the actions of an entry.
import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  ConfirmDelete,
  Data,
  DataTable,
  DateText,
  Hours,
  LinkButton,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import type { Page, SearchEntry } from "./types/index.ts";

function EntryActions({ entry }: { entry: SearchEntry }) {
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const resume = async () => {
    try {
      await api.post(`/api/v1/timer/resume/${entry.id}`, {});
      toast(t("Timer started"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const remove = async () => {
    await api.del(`/api/v1/time-entries/${entry.id}`);
    await client.invalidateQueries({ queryKey: ["search-entries"] });
    toast(t("Entry deleted"));
  };
  return (
    <span className="row">
      <Button small onClick={() => void resume()}>
        {t("Resume")}
      </Button>
      <LinkButton small to={`/time-entries/${entry.id}/edit`}>
        {t("Edit")}
      </LinkButton>
      <Button small variant="danger" onClick={() => setAsking(true)}>
        {t("Delete")}
      </Button>
      <ConfirmDelete
        open={asking}
        title={t("Delete Entry")}
        lost={t("The entry will be deleted. This cannot be undone.")}
        label={t("Delete")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </span>
  );
}

export default function Search() {
  return (
    <Stack gap="large">
      <PageHead title={t("Search Results")} sub={t("Search time entries")} />
      <DataTable<SearchEntry>
        id="search-entries"
        load={(params) => api.get<Page<SearchEntry>>("/api/v1/search/entries", params)}
        columns={[
          {
            id: "project",
            label: t("Project"),
            render: (entry) =>
              entry.projectName ? (
                <Data>{entry.projectName}</Data>
              ) : entry.clientName ? (
                <Data>{entry.clientName}</Data>
              ) : (
                <span className="muted">{t("N/A")}</span>
              ),
          },
          { id: "start", label: t("Start"), render: (entry) => <DateText value={entry.startTime} /> },
          {
            id: "end",
            label: t("End"),
            render: (entry) => (entry.endTime ? <DateText value={entry.endTime} /> : <span className="muted">—</span>),
          },
          {
            id: "duration",
            label: t("Duration"),
            end: true,
            render: (entry) => <Hours seconds={entry.durationSeconds} />,
          },
          {
            id: "notes",
            label: t("Notes"),
            render: (entry) => (entry.notes ? <Data>{entry.notes}</Data> : <span className="muted">—</span>),
          },
          {
            id: "tags",
            label: t("Tags"),
            render: (entry) => (entry.tags ? <Data>{entry.tags}</Data> : <span className="muted">—</span>),
          },
          { id: "actions", label: t("Actions"), render: (entry) => <EntryActions entry={entry} /> },
        ]}
        empty={{
          title: t("No results found"),
          text: t("Try a different query or check your spelling."),
        }}
      />
    </Stack>
  );
}
