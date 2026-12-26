// A text box with the @ name help: typing @username offers the active people to pick from.
// The old program: app/static/mentions.js, with the list of /api/users/search.
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { api } from "./api.ts";
import { t } from "./t.ts";
import { Avatar, cx } from "./ui.tsx";

interface PersonHit {
  id: number;
  username: string;
  display_name: string;
  avatar_url?: string | null;
}

interface UsersReply {
  users: PersonHit[];
}

export interface MentionTextareaProps {
  id: string;
  value: string;
  onChange: (value: string) => void;
  rows?: number;
  placeholder?: string;
  maxLength?: number;
  required?: boolean;
  "aria-invalid"?: boolean;
  "aria-describedby"?: string;
}

/** The text box and the list of people that opens under an `@` before the cursor. */
export function MentionTextarea({ id, value, onChange, rows = 4, placeholder, maxLength, required, ...aria }: MentionTextareaProps) {
  const area = useRef<HTMLTextAreaElement>(null);
  const listId = useId();
  const [start, setStart] = useState<number | null>(null);
  const [query, setQuery] = useState<string | null>(null);
  const [people, setPeople] = useState<PersonHit[]>([]);
  const [selected, setSelected] = useState(0);

  // Look the people up, a short moment after the last key.
  useEffect(() => {
    if (query === null) return;
    let stale = false;
    const timer = window.setTimeout(() => {
      api
        .get<UsersReply>("/api/users/search", { q: query })
        .then(
          (reply) => {
            if (stale) return;
            setPeople((reply.users ?? []).slice(0, 10));
            setSelected(0);
          },
          () => {
            if (!stale) setPeople([]);
          },
        );
    }, 150);
    return () => {
      stale = true;
      window.clearTimeout(timer);
    };
  }, [query]);

  const findMention = (el: HTMLTextAreaElement): { at: number; text: string } | null => {
    const before = el.value.slice(0, el.selectionStart);
    const at = before.lastIndexOf("@");
    if (at === -1) return null;
    const previous = at > 0 ? before[at - 1] : "";
    if (previous && /[\w.@-]/.test(previous)) return null;
    const text = before.slice(at + 1);
    if (/\s/.test(text)) return null;
    return { at, text };
  };

  const track = (el: HTMLTextAreaElement) => {
    const found = findMention(el);
    if (!found) {
      setQuery(null);
      return;
    }
    setStart(found.at);
    setQuery(found.text);
  };

  const insert = (person: PersonHit) => {
    const el = area.current;
    if (!el || start === null) return;
    const cursor = el.selectionStart;
    const mention = `@${person.username} `;
    const next = `${value.slice(0, start)}${mention}${value.slice(cursor)}`;
    const position = start + mention.length;
    onChange(next);
    setQuery(null);
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(position, position);
    });
  };

  const onKey = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (query === null || people.length === 0) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setSelected((index) => Math.min(index + 1, people.length - 1));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setSelected((index) => Math.max(index - 1, 0));
    } else if (event.key === "Enter" || event.key === "Tab") {
      event.preventDefault();
      const picked = people[selected];
      if (picked) insert(picked);
    } else if (event.key === "Escape") {
      event.preventDefault();
      setQuery(null);
    }
  };

  // The list sits right under the box; close it when the focus leaves both.
  const onBlur = () => {
    window.setTimeout(() => {
      const active = document.activeElement as HTMLElement | null;
      if (active?.closest(".mention-box")) return;
      setQuery(null);
    }, 180);
  };

  return (
    <div className="mention-box">
      <textarea
        ref={area}
        id={id}
        rows={rows}
        value={value}
        placeholder={placeholder}
        maxLength={maxLength}
        required={required}
        aria-invalid={aria["aria-invalid"]}
        aria-describedby={aria["aria-describedby"]}
        aria-autocomplete="list"
        aria-controls={query !== null && people.length ? listId : undefined}
        aria-expanded={query !== null && people.length > 0}
        onChange={(e) => {
          onChange(e.target.value);
          track(e.target);
        }}
        onKeyDown={onKey}
        onBlur={onBlur}
      />
      {query !== null && people.length > 0 && (
        <ul className={cx("mention-list")} id={listId} role="listbox" aria-label={t("People")}>
          {people.map((person, index) => (
            <li
              key={person.id}
              role="option"
              aria-selected={index === selected}
              data-raw=""
              onMouseDown={(e) => {
                e.preventDefault();
                insert(person);
              }}
            >
              <Avatar name={person.display_name || person.username} src={person.avatar_url} size={24} />
              <span className="mention-pick">
                <strong>{person.display_name || person.username}</strong>
                <span className="muted">@{person.username}</span>
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
