import { expect, it } from "vitest";
import type { Area } from "../kit/area.ts";

// Every area is found by itself through src/areas/<area>/index.ts (see areas.ts).
const found = import.meta.glob<Partial<Area>>("../areas/*/index.ts", { eager: true });

/** `/goals/:id`, `/goals/{id}` and `/goals/$id` are the same screen path. */
const shape = (path: string) => path.replace(/(:\w+|\{[^}]*\}|\$\w+)/g, "*").replace(/\/$/, "") || "/";
const areaOf = (key: string) => key.split("/")[2] ?? key;

it("no two areas declare the same screen path, menu id, command id, settings page id or widget id", () => {
  const seen = new Map<string, { area: string; item: string }>();
  const doubles: string[] = [];
  const check = (kind: string, id: string, area: string) => {
    const key = `${kind}\u0000${id}`;
    const first = seen.get(key);
    if (first && first.area !== area) doubles.push(`${kind} "${id}" in ${first.area} and ${area}`);
    else if (!first) seen.set(key, { area, item: id });
  };
  for (const [key, area] of Object.entries(found)) {
    const name = areaOf(key);
    for (const route of area.routes ?? []) check("screen path", shape(route.path), name);
    for (const entry of area.menu ?? []) check("menu id", entry.id, name);
    for (const command of area.commands ?? []) check("command id", command.id, name);
    for (const page of area.settingsPages ?? []) check("settings page id", page.id, name);
    for (const widget of area.widgets ?? []) check("widget id", widget.id, name);
  }
  expect(doubles, doubles.join("\n")).toEqual([]);
});
