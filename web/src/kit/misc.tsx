// A large area to drop files on, a page for printing, and a timeline.
import { useState, type ReactNode } from "react";
import { t } from "./t.ts";
import { Button, DateText } from "./ui.tsx";

export function FileDrop({ onFiles, accept, multiple = true, label }: { onFiles: (files: File[]) => void; accept?: string; multiple?: boolean; label?: string }) {
  const [over, setOver] = useState(false);
  return (
    <label
      className={over ? "filedrop big over" : "filedrop big"}
      onDragOver={(e) => {
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(false);
        const files = [...e.dataTransfer.files];
        if (files.length) onFiles(multiple ? files : files.slice(0, 1));
      }}
    >
      <strong>{label ?? t("Choose a file")}</strong>
      <span className="muted">{t("or drop it here")}</span>
      <input
        className="sr-only"
        type="file"
        accept={accept}
        multiple={multiple}
        onChange={(e) => {
          if (e.target.files?.length) onFiles([...e.target.files]);
          e.target.value = "";
        }}
      />
    </label>
  );
}

/** What stands in it is printed alone, without the menu and the bars. */
export function PrintView({ children }: { children: ReactNode }) {
  return (
    <div className="printview">
      <div className="row end no-print">
        <Button onClick={() => window.print()}>{t("Print")}</Button>
      </div>
      {children}
    </div>
  );
}

export function Timeline({ items }: { items: { id: string | number; at: string; title: ReactNode; text?: ReactNode }[] }) {
  return (
    <ol className="timeline">
      {items.map((item) => (
        <li key={item.id}>
          <DateText value={item.at} />
          <div>{item.title}</div>
          {item.text && <div className="muted">{item.text}</div>}
        </li>
      ))}
    </ol>
  );
}
