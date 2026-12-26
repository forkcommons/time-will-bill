import { useEffect, useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import {
  addDays,
  addMonths,
  api,
  Button,
  Card,
  DateText,
  ErrorBox,
  LinkButton,
  Loading,
  monthTitle,
  PageHead,
  Row,
  Stack,
  t,
  today,
  useSettings,
} from "../../kit";
import type { GanttData, GanttItem } from "./types/index.ts";

const ROW_HEIGHT = 40;
const LABEL_WIDTH = 220;

const dayNumber = (date: string) => Math.round(Date.parse(`${date}T00:00:00Z`) / 86_400_000);
const daysBetween = (from: string, to: string) => dayNumber(to) - dayNumber(from);

export default function GanttPage() {
  const settings = useSettings();
  const [address, setAddress] = useSearchParams();
  const projectId = address.get("project_id") ?? "";
  const firstDay = today(settings.timezone);
  const [startDate, setStartDate] = useState(addDays(firstDay, -90));
  const [endDate, setEndDate] = useState(addDays(firstDay, 90));
  const [projects, setProjects] = useState<{ id: number; name: string }[]>([]);
  const arrowId = useId();

  const query = useQuery({
    queryKey: ["gantt", projectId, startDate, endDate],
    queryFn: () =>
      api.get<GanttData>("/api/v1/gantt", {
        project_id: projectId ? Number(projectId) : undefined,
        start_date: startDate,
        end_date: endDate,
      }),
  });

  // The filter keeps every active project the first, unfiltered answer had.
  useEffect(() => {
    if (!projectId && query.data) {
      setProjects(
        query.data.data
          .filter((item) => item.type === "project")
          .map((item) => ({ id: item.project_id, name: item.name })),
      );
    }
  }, [projectId, query.data]);

  const data = query.data;
  const span = data ? Math.max(1, daysBetween(data.start_date, data.end_date) + 1) : 1;
  // A whole range fits the screen when it is short; a long range keeps the bars readable.
  const dayWidth = Math.max(4, Math.min(24, Math.round(900 / span)));
  const timelineWidth = span * dayWidth;
  const x = (date: string) => (data ? daysBetween(data.start_date, date) * dayWidth : 0);
  const barWidth = (item: GanttItem) =>
    Math.max(4, (daysBetween(item.start, item.end) + 1) * dayWidth);

  const months = (() => {
    if (!data) return [];
    const out: { key: string; start: number; width: number }[] = [];
    let cursor = `${data.start_date.slice(0, 7)}-01`;
    const last = `${data.end_date.slice(0, 7)}-01`;
    while (cursor <= last) {
      const next = addMonths(cursor, 1);
      const segStart = cursor < data.start_date ? data.start_date : cursor;
      const segEnd = addDays(next, -1) > data.end_date ? data.end_date : addDays(next, -1);
      if (segEnd >= segStart) {
        out.push({
          key: cursor,
          start: x(segStart),
          width: (daysBetween(segStart, segEnd) + 1) * dayWidth,
        });
      }
      cursor = next;
    }
    return out;
  })();

  const items = data?.data ?? [];
  const indexOf = new Map(items.map((item, index) => [item.id, index]));
  const arrows = data
    ? items.flatMap((item, index) => {
        if (item.type !== "task") return [];
        return item.dependencies.flatMap((dep) => {
          const before = indexOf.get(dep);
          if (before === undefined) return [];
          const depItem = items[before]!;
          const fromX = x(depItem.end) + dayWidth;
          const toX = x(item.start);
          const y1 = before * ROW_HEIGHT + ROW_HEIGHT / 2;
          const y2 = index * ROW_HEIGHT + ROW_HEIGHT / 2;
          const bend = fromX + 8 < toX - 8 ? (fromX + toX) / 2 : Math.max(fromX, toX) + 10;
          return [
            {
              key: `${dep}-${item.id}`,
              d: `M ${fromX} ${y1} H ${bend} V ${y2} H ${toX}`,
            },
          ];
        });
      })
    : [];

  const hrefOf = (item: GanttItem) =>
    item.type === "project" ? `/projects/${item.project_id}` : `/tasks/${item.task_id ?? ""}`;

  const nameOf = (id: string) => items.find((item) => item.id === id)?.name ?? id;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Gantt Chart")}
        sub={t("Project timeline visualization")}
        actions={
          <LinkButton
            to={`/tasks/new?next=/gantt${projectId ? `&project_id=${projectId}` : ""}`}
            variant="primary"
          >
            {t("Add task")}
          </LinkButton>
        }
      />
      <Card>
        <Row>
          <label className="filter">
            <span>{t("Project")}</span>
            <select
              aria-label={t("Project")}
              value={projectId}
              onChange={(e) => {
                const next = new URLSearchParams(address);
                if (e.target.value) next.set("project_id", e.target.value);
                else next.delete("project_id");
                setAddress(next, { replace: true });
              }}
            >
              <option value="">{t("All Projects")}</option>
              {projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
          <label className="filter">
            <span>{t("Start Date")}</span>
            <input
              type="date"
              aria-label={t("Start Date")}
              value={startDate}
              onChange={(e) => e.target.value && setStartDate(e.target.value)}
            />
          </label>
          <label className="filter">
            <span>{t("End Date")}</span>
            <input
              type="date"
              aria-label={t("End Date")}
              value={endDate}
              onChange={(e) => e.target.value && setEndDate(e.target.value)}
            />
          </label>
          <Button onClick={() => void query.refetch()}>{t("Refresh")}</Button>
        </Row>
      </Card>
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {data && (
        <Card
          title={t("Timeline")}
          actions={
            <span className="muted">
              <DateText value={data.start_date} /> – <DateText value={data.end_date} />
            </span>
          }
        >
          {items.length === 0 ? (
            <p className="muted">{t("No active projects with tasks in this range.")}</p>
          ) : (
            <div style={{ overflowX: "auto" }}>
              <div style={{ minInlineSize: LABEL_WIDTH + timelineWidth }}>
                <div style={{ display: "flex", blockSize: 32 }}>
                  <div style={{ inlineSize: LABEL_WIDTH, flexShrink: 0 }} />
                  <div style={{ position: "relative", inlineSize: timelineWidth }}>
                    {months.map((month) => (
                      <span
                        key={month.key}
                        data-fmt=""
                        style={{
                          position: "absolute",
                          insetInlineStart: month.start,
                          inlineSize: month.width,
                          paddingInlineStart: 4,
                          borderInlineEnd: "1px solid var(--line)",
                          fontSize: "0.8rem",
                          color: "var(--muted)",
                          whiteSpace: "nowrap",
                          overflow: "hidden",
                        }}
                      >
                        {month.width >= 60 ? monthTitle(month.key) : ""}
                      </span>
                    ))}
                  </div>
                </div>
                <div style={{ position: "relative" }}>
                  {items.map((item) => {
                    const width = barWidth(item);
                    const isProject = item.type === "project";
                    const title =
                      item.type === "task" && item.dependencies.length
                        ? t("{name}: {start} to {end}, {progress}%. After: {after}", {
                            name: item.name,
                            start: item.start,
                            end: item.end,
                            progress: item.progress,
                            after: item.dependencies.map(nameOf).join(", "),
                          })
                        : t("{name}: {start} to {end}, {progress}%", {
                            name: item.name,
                            start: item.start,
                            end: item.end,
                            progress: item.progress,
                          });
                    return (
                      <div
                        key={item.id}
                        style={{
                          display: "flex",
                          blockSize: ROW_HEIGHT,
                          borderBlockEnd: "1px solid var(--line)",
                        }}
                      >
                        <div
                          style={{
                            inlineSize: LABEL_WIDTH,
                            flexShrink: 0,
                            display: "flex",
                            alignItems: "center",
                            gap: 8,
                            paddingInlineStart: isProject ? 0 : 16,
                            position: "sticky",
                            insetInlineStart: 0,
                            background: "var(--surface)",
                            zIndex: 1,
                            overflow: "hidden",
                          }}
                        >
                          <Link to={hrefOf(item)} title={title} style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                            {isProject ? <strong>{item.name}</strong> : item.name}
                          </Link>
                          <span className="muted" data-fmt="" style={{ fontSize: "0.8rem" }}>
                            {item.progress}%
                          </span>
                        </div>
                        <div style={{ position: "relative", inlineSize: timelineWidth, flexShrink: 0 }}>
                          <Link
                            to={hrefOf(item)}
                            aria-label={t("Open {name}", { name: item.name })}
                            title={title}
                            style={{
                              position: "absolute",
                              insetInlineStart: x(item.start),
                              insetBlockStart: isProject ? 10 : 8,
                              blockSize: isProject ? 20 : 24,
                              inlineSize: width,
                              background: `#${item.color}`,
                              borderRadius: 6,
                              overflow: "hidden",
                              display: "block",
                            }}
                          >
                            <span
                              style={{
                                display: "block",
                                blockSize: "100%",
                                inlineSize: `${Math.max(0, Math.min(100, item.progress))}%`,
                                background: "rgba(255, 255, 255, 0.45)",
                              }}
                            />
                          </Link>
                        </div>
                      </div>
                    );
                  })}
                  {arrows.length > 0 && (
                    <svg
                      aria-hidden="true"
                      style={{
                        position: "absolute",
                        insetInlineStart: LABEL_WIDTH,
                        insetBlockStart: 0,
                        inlineSize: timelineWidth,
                        blockSize: items.length * ROW_HEIGHT,
                        pointerEvents: "none",
                      }}
                    >
                      <defs>
                        <marker
                          id={arrowId}
                          viewBox="0 0 6 6"
                          refX="5"
                          refY="3"
                          markerWidth="6"
                          markerHeight="6"
                          orient="auto"
                        >
                          <path d="M0,0 L6,3 L0,6 Z" fill="var(--muted)" />
                        </marker>
                      </defs>
                      {arrows.map((arrow) => (
                        <path
                          key={arrow.key}
                          d={arrow.d}
                          fill="none"
                          stroke="var(--muted)"
                          strokeWidth={1.5}
                          markerEnd={`url(#${arrowId})`}
                        />
                      ))}
                    </svg>
                  )}
                </div>
              </div>
            </div>
          )}
        </Card>
      )}
    </Stack>
  );
}
