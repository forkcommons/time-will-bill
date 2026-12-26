// Search and choose (with "make new"), tags and files.
import { useEffect, useId, useState, type KeyboardEvent } from "react";
import { t } from "./t.ts";
import { ErrorBox } from "./ui.tsx";

export interface Option {
  value: string | number;
  label: string;
}

interface Aria {
  id: string;
  "aria-invalid"?: boolean;
  "aria-describedby"?: string;
  required?: boolean;
}

/** A box to type in; the matches are listed under it. */
export function SearchChoice({ value, onChange, load, create, ...aria }: Aria & { value: Option | null; onChange: (value: Option | null) => void; load: (query: string) => Promise<Option[]>; create?: (name: string) => Promise<Option> }) {
  const [text, setText] = useState<string | null>(null);
  const [options, setOptions] = useState<Option[]>([]);
  const [active, setActive] = useState(0);
  const [error, setError] = useState<unknown>(null);
  const list = useId();
  const open = text !== null;
  useEffect(() => {
    if (text === null) return;
    let stale = false;
    const timer = setTimeout(() => {
      load(text).then(
        (found) => !stale && (setOptions(found), setActive(0), setError(null)),
        (e: unknown) => !stale && setError(e),
      );
    }, 150);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
    // load is a new function on each render of the form
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text]);
  const name = (text ?? "").trim();
  const canMake = Boolean(create && name && !options.some((o) => o.label.toLowerCase() === name.toLowerCase()));
  const count = options.length + (canMake ? 1 : 0);
  const pick = async (index: number) => {
    try {
      const option = options[index] ?? (canMake ? await create!(name) : null);
      if (option) onChange(option);
      setText(null);
    } catch (e) {
      setError(e);
    }
  };
  const keys = (e: KeyboardEvent) => {
    if (!open) return void (e.key === "ArrowDown" && setText(""));
    if (e.key === "ArrowDown") setActive((active + 1) % Math.max(count, 1));
    else if (e.key === "ArrowUp") setActive((active - 1 + count) % Math.max(count, 1));
    else if (e.key === "Enter") void pick(active);
    else if (e.key === "Escape") setText(null);
    else return;
    e.preventDefault();
  };
  return (
    <div className="combo">
      <input
        {...aria}
        role="combobox"
        aria-expanded={open}
        aria-controls={list}
        aria-autocomplete="list"
        aria-activedescendant={open && count ? `${list}-${active}` : undefined}
        autoComplete="off"
        value={text ?? value?.label ?? ""}
        onFocus={(e) => e.target.select()}
        onClick={() => !open && setText("")}
        onChange={(e) => {
          setText(e.target.value);
          if (!e.target.value) onChange(null);
        }}
        onKeyDown={keys}
        onBlur={() => setText(null)}
      />
      <ul role="listbox" id={list} hidden={!open} onMouseDown={(e) => e.preventDefault()}>
        {options.map((option, i) => (
          <li key={option.value} id={`${list}-${i}`} role="option" aria-selected={i === active} onClick={() => pick(i)} data-raw="">
            {option.label}
          </li>
        ))}
        {canMake && (
          <li id={`${list}-${options.length}`} role="option" aria-selected={active === options.length} onClick={() => pick(options.length)}>
            {t("Make new: {name}", { name })}
          </li>
        )}
        {!count && <li role="option" aria-selected={false} aria-disabled="true">{t("Nothing found")}</li>}
      </ul>
      <ErrorBox error={error} />
    </div>
  );
}

export function TagsInput({ value, onChange, suggestions, ...aria }: Aria & { value: string[]; onChange: (value: string[]) => void; suggestions?: string[] }) {
  const [text, setText] = useState("");
  const listId = useId();
  const add = () => {
    const tag = text.trim().replace(/,$/, "").trim();
    if (tag && !value.includes(tag)) onChange([...value, tag]);
    setText("");
  };
  return (
    <div className="tags">
      {value.map((tag) => (
        <span key={tag} className="chip" data-raw="">
          {tag}
          <button type="button" aria-label={t("Remove {name}", { name: tag })} onClick={() => onChange(value.filter((x) => x !== tag))}>✕</button>
        </span>
      ))}
      {suggestions && suggestions.length > 0 && (
        <datalist id={listId}>
          {suggestions.map((suggestion) => <option key={suggestion} value={suggestion} />)}
        </datalist>
      )}
      <input
        {...aria}
        list={suggestions && suggestions.length > 0 ? listId : undefined}
        required={aria.required && !value.length}
        value={text}
        onChange={(e) => (e.target.value.endsWith(",") ? add() : setText(e.target.value))}
        onKeyDown={(e) => {
          if (e.key === "Enter" && text.trim()) {
            e.preventDefault();
            add();
          } else if (e.key === "Backspace" && !text) onChange(value.slice(0, -1));
        }}
        onBlur={add}
      />
    </div>
  );
}

function Preview({ file }: { file: File }) {
  const [url, setUrl] = useState("");
  useEffect(() => {
    if (!file.type.startsWith("image/")) return;
    const next = URL.createObjectURL(file);
    setUrl(next);
    return () => URL.revokeObjectURL(next);
  }, [file]);
  return (
    <figure className="preview">
      {url && <img src={url} alt="" />}
      <figcaption data-raw="">{file.name}</figcaption>
    </figure>
  );
}

/** One file or several; pictures are shown. `current` is the address of the picture that is saved now. */
export function FileInput({ value, onChange, accept, multiple, current, ...aria }: Aria & { value: File[]; onChange: (files: File[]) => void; accept?: string; multiple?: boolean; current?: string }) {
  const [over, setOver] = useState(false);
  return (
    <div
      className={over ? "filedrop over" : "filedrop"}
      onDragOver={(e) => {
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(false);
        const files = [...e.dataTransfer.files];
        onChange(multiple ? [...value, ...files] : files.slice(0, 1));
      }}
    >
      <label className="btn plain">
        {multiple ? t("Choose files") : t("Choose a file")}
        <input {...aria} required={aria.required && !value.length && !current} className="sr-only" type="file" accept={accept} multiple={multiple} onChange={(e) => onChange([...(e.target.files ?? [])])} />
      </label>
      <span className="muted">{t("or drop it here")}</span>
      <div className="row">
        {!value.length && current && <img className="preview-current" src={current} alt={t("Current picture")} />}
        {value.map((file) => <Preview key={file.name + file.size} file={file} />)}
      </div>
    </div>
  );
}
