// Small help tips, help boxes and "new here" marks (old onboarding-enhanced.js), in own words.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Dialog } from "./overlay.tsx";
import { t } from "./t.ts";

const DISCOVERED_KEY = "twb.discovered_features";
/** Set to "true" after the first-run tour is finished; cleared by "Show the tour again". */
export const TOUR_KEY = "twb.onboarding.completed";

function discovered(): string[] {
  try {
    const raw = localStorage.getItem(DISCOVERED_KEY);
    const parsed: unknown = raw ? JSON.parse(raw) : [];
    return Array.isArray(parsed) ? parsed.filter((item): item is string => typeof item === "string") : [];
  } catch {
    return [];
  }
}

function remember(feature: string) {
  try {
    const list = discovered();
    if (!list.includes(feature)) {
      list.push(feature);
      localStorage.setItem(DISCOVERED_KEY, JSON.stringify(list));
    }
  } catch {
    // No storage: the mark shows again on the next visit.
  }
}

/** Forget the features seen so far ("Show the tour again"). */
export function resetNewHere() {
  try {
    localStorage.removeItem(DISCOVERED_KEY);
  } catch {
    // No storage.
  }
}

/** A small question-mark button that shows a short help tip. `text` is translated with t(). */
export function HelpTip({ text, label }: { text: string; label?: string }) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const root = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (event: PointerEvent) => {
      if (!root.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [open]);
  return (
    <span className="tip" ref={root}>
      <button
        type="button"
        className="tip-btn"
        aria-label={label ?? t("Help")}
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => setOpen((value) => !value)}
        onKeyDown={(event) => {
          if (event.key === "Escape") setOpen(false);
        }}
      >
        ?
      </button>
      {open && (
        <span className="tip-pop" role="note" id={id}>
          {text}
        </span>
      )}
    </span>
  );
}

export interface HelpTopic {
  /** Already translated with t(). */
  title: string;
  /** Already translated with t(). */
  points: string[];
}

/** A help button next to a field or a section; it opens a box with short help points. */
export function HelpBox({ title, points, label }: HelpTopic & { label?: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        className="help-box-btn"
        aria-label={label ?? t("Help about {name}", { name: title })}
        onClick={() => setOpen(true)}
      >
        ?
      </button>
      <Dialog open={open} title={title} onClose={() => setOpen(false)}>
        <ul className="help-list">
          {points.map((point) => (
            <li key={point}>{point}</li>
          ))}
        </ul>
      </Dialog>
    </>
  );
}

/** A "new here" mark on a feature; it goes away after the first use in this browser. */
export function NewHere({ feature, text, children }: { feature: string; text: string; children: ReactNode }) {
  const [seen, setSeen] = useState(() => discovered().includes(feature));
  const mark = () => {
    if (seen) return;
    remember(feature);
    setSeen(true);
  };
  if (seen) return <span className="newhere">{children}</span>;
  return (
    <span className="newhere" title={text} onClickCapture={mark}>
      {children}
      <span className="newhere-mark" aria-hidden="true">!</span>
      <span className="sr-only">{text}</span>
    </span>
  );
}
