// Ctrl+K: go anywhere and search. "?": the keys.
import { useEffect, useState, type KeyboardEvent } from "react";
import { useNavigate } from "react-router";
import type { SearchHit } from "../kit/area.ts";
import { allowed, useMe } from "../kit/me.ts";
import { Dialog, useToast } from "../kit/overlay.tsx";
import { t } from "../kit/t.ts";
import { commands, menu, searches } from "./areas.ts";

interface Choice {
  label: string;
  to?: string;
  run?: () => void | Promise<unknown>;
  data: boolean;
}

export function Palette({ open, onClose }: { open: boolean; onClose: () => void }) {
  const me = useMe();
  const navigate = useNavigate();
  const toast = useToast();
  const [text, setText] = useState("");
  const [found, setFound] = useState<SearchHit[]>([]);
  const [active, setActive] = useState(0);
  useEffect(() => {
    setText("");
  }, [open]);
  useEffect(() => {
    setActive(0);
    setFound([]);
    const query = text.trim();
    if (query.length < 2) return;
    let stale = false;
    const timer = setTimeout(() => {
      void Promise.allSettled(searches.map((search) => search(query))).then((results) => {
        if (!stale) setFound(results.flatMap((r) => (r.status === "fulfilled" ? r.value : [])));
      });
    }, 200);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [text]);

  const places = [...commands, ...menu]
    .filter((x) => allowed(me, x))
    .map((x): Choice => ({ label: t(x.label), to: x.to, run: "run" in x ? x.run : undefined, data: false }));
  const hits = [
    ...places.filter((p, i) => p.label.toLowerCase().includes(text.trim().toLowerCase()) && (!p.to || places.findIndex((x) => x.to === p.to) === i)),
    ...found.map((h): Choice => ({ ...h, data: true })),
  ];
  const go = (hit: Choice) => {
    onClose();
    if (hit.to) void navigate(hit.to);
    else void Promise.resolve(hit.run?.()).catch((e: Error) => toast(e.message, { tone: "bad" }));
  };
  const keys = (e: KeyboardEvent) => {
    if (e.key === "ArrowDown") setActive((active + 1) % Math.max(hits.length, 1));
    else if (e.key === "ArrowUp") setActive((active - 1 + hits.length) % Math.max(hits.length, 1));
    else if (e.key === "Enter" && hits[active]) go(hits[active]);
    else return;
    e.preventDefault();
  };
  return (
    <Dialog open={open} title={t("Search and go to")} onClose={onClose}>
      <div className="palette">
        <input data-autofocus role="combobox" aria-expanded="true" aria-controls="palette-list" aria-activedescendant={hits[active] ? `palette-${active}` : undefined} aria-label={t("Search")} placeholder={t("Type a page or a name")} value={text} onChange={(e) => setText(e.target.value)} onKeyDown={keys} />
        <ul id="palette-list" role="listbox" aria-label={t("Results")}>
          {hits.map((hit, i) => (
            <li key={(hit.to ?? "") + hit.label} id={`palette-${i}`} role="option" aria-selected={i === active} data-raw={hit.data ? "" : undefined} onClick={() => go(hit)}>
              {hit.label}
            </li>
          ))}
        </ul>
        {!hits.length && <p className="muted">{t("Nothing found")}</p>}
      </div>
    </Dialog>
  );
}

export function KeysHelp({ open, onClose }: { open: boolean; onClose: () => void }) {
  const me = useMe();
  const rows: [string, string][] = [
    ["Ctrl+K", t("Search and go to")],
    ["?", t("Keys")],
    ["Ctrl+B", t("Show or hide the menu")],
    ["Ctrl+D", t("Light or dark")],
    ["Esc", t("Close")],
    ...commands.filter((c) => c.keys && allowed(me, c)).map((c): [string, string] => [c.keys!, t(c.label)]),
  ];
  return (
    <Dialog open={open} title={t("Keys")} onClose={onClose}>
      <table>
        <tbody>
          {rows.map(([key, label]) => (
            <tr key={key}>
              <th scope="row"><kbd>{key}</kbd></th>
              <td>{label}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </Dialog>
  );
}
