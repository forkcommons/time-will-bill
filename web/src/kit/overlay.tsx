import { createContext, useCallback, useContext, useEffect, useId, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { Link } from "react-router";
import { Button, cx, ErrorBox } from "./ui.tsx";
import { t } from "./t.ts";

export function Dialog({ title, open, onClose, children, actions, wide }: { title: string; open: boolean; onClose: () => void; children: ReactNode; actions?: ReactNode; wide?: boolean }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const dialog = ref.current;
    if (!dialog || !open) return;
    const before = document.activeElement as HTMLElement | null;
    dialog.showModal();
    dialog.querySelector<HTMLElement>("[data-autofocus]")?.focus();
    return () => {
      dialog.close();
      before?.focus();
    };
  }, [open]);
  if (!open) return null;
  return (
    <dialog
      ref={ref}
      className={cx("dialog", wide && "wide")}
      aria-labelledby={id}
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onClick={(e) => e.target === ref.current && onClose()}
    >
      <div className="dialog-box">
        <header>
          <h2 id={id}>{title}</h2>
          <button type="button" className="icon-btn" aria-label={t("Close")} onClick={onClose}>✕</button>
        </header>
        <div className="dialog-body">{children}</div>
        {actions && <footer className="row end">{actions}</footer>}
      </div>
    </dialog>
  );
}

/** Asks first and says what will be lost. */
export function ConfirmDelete({ open, title, lost, label, onClose, onDelete }: { open: boolean; title: string; lost: string; label?: string; onClose: () => void; onDelete: () => Promise<unknown> | void }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      await onDelete();
      onClose();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      title={title}
      onClose={onClose}
      actions={
        <>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button variant="danger" disabled={busy} onClick={run}>{label ?? t("Delete")}</Button>
        </>
      }
    >
      <p>{lost}</p>
      <ErrorBox error={error} />
    </Dialog>
  );
}

interface Toast {
  id: number;
  text: string;
  tone: "good" | "bad";
  undo?: () => void;
}
type Show = (text: string, options?: { tone?: "good" | "bad"; undo?: () => void }) => void;
const ToastContext = createContext<Show>(() => {});
/** const toast = useToast(); toast(t("Saved"), { undo }) */
export const useToast = () => useContext(ToastContext);

export function ToastProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const next = useRef(1);
  const drop = useCallback((id: number) => setToasts((all) => all.filter((x) => x.id !== id)), []);
  const show = useCallback<Show>(
    (text, options) => {
      const id = next.current++;
      setToasts((all) => [...all.slice(-3), { id, text, tone: options?.tone ?? "good", undo: options?.undo }]);
      // A message with "Undo" or an error stays longer.
      setTimeout(() => drop(id), options?.undo || options?.tone === "bad" ? 10000 : 4000);
    },
    [drop],
  );
  return (
    <ToastContext.Provider value={show}>
      {children}
      <div className="toasts" role="status" aria-live="polite">
        {toasts.map((toast) => (
          <div key={toast.id} className={cx("toast", toast.tone)}>
            <span>{toast.text}</span>
            {toast.undo && (
              <button
                type="button"
                className="link-btn"
                onClick={() => {
                  toast.undo?.();
                  drop(toast.id);
                }}
              >
                {t("Undo")}
              </button>
            )}
            <button type="button" className="icon-btn" aria-label={t("Close")} onClick={() => drop(toast.id)}>✕</button>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}

export function Tabs({ tabs, value, onChange, label }: { tabs: { id: string; label: string; content?: ReactNode }[]; value?: string; onChange?: (id: string) => void; label: string }) {
  const [own, setOwn] = useState(tabs[0]?.id ?? "");
  const active = value ?? own;
  const base = useId();
  const pick = (id: string) => {
    setOwn(id);
    onChange?.(id);
  };
  const keys = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const rtl = document.documentElement.dir === "rtl" ? -1 : 1;
    const index = (tabs.findIndex((x) => x.id === active) + step * rtl + tabs.length) % tabs.length;
    pick(tabs[index]!.id);
    (e.currentTarget.children[index] as HTMLElement).focus();
  };
  const content = tabs.find((x) => x.id === active)?.content;
  return (
    <div>
      <div className="tabs" role="tablist" aria-label={label} onKeyDown={keys}>
        {tabs.map((tab) => (
          <button
            key={tab.id}
            type="button"
            role="tab"
            id={`${base}-${tab.id}`}
            aria-selected={tab.id === active}
            tabIndex={tab.id === active ? 0 : -1}
            onClick={() => pick(tab.id)}
          >
            {tab.label}
          </button>
        ))}
      </div>
      {content !== undefined && (
        <div role="tabpanel" className="tabpanel" aria-labelledby={`${base}-${active}`} tabIndex={0}>{content}</div>
      )}
    </div>
  );
}

export interface MenuItem {
  label: string;
  to?: string;
  onSelect?: () => void;
  danger?: boolean;
  checked?: boolean;
  /** The label is a name from the database or of a language. */
  raw?: boolean;
}

/** A button that opens a short list of actions. */
export function Menu({ label, items, button, className }: { label: string; items: MenuItem[]; button?: ReactNode; className?: string }) {
  const [open, setOpen] = useState(false);
  const root = useRef<HTMLDivElement>(null);
  const id = useId();
  useEffect(() => {
    if (!open) return;
    const outside = (e: Event) => !root.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("pointerdown", outside);
    root.current?.querySelector<HTMLElement>("[role^=menuitem]")?.focus();
    return () => document.removeEventListener("pointerdown", outside);
  }, [open]);
  const close = () => {
    setOpen(false);
    root.current?.querySelector<HTMLElement>("button")?.focus();
  };
  const keys = (e: KeyboardEvent) => {
    if (e.key === "Escape") return close();
    if (e.key === "Tab") return setOpen(false);
    const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const all = [...root.current!.querySelectorAll<HTMLElement>("[role^=menuitem]")];
    all[(all.indexOf(document.activeElement as HTMLElement) + step + all.length) % all.length]?.focus();
  };
  return (
    <div className={cx("menu", className)} ref={root}>
      <button type="button" className={button ? "icon-btn" : "btn plain"} aria-haspopup="menu" aria-expanded={open} aria-controls={open ? id : undefined} onClick={() => setOpen(!open)}>
        {button ?? label}
        {button && <span className="sr-only">{label}</span>}
      </button>
      {open && (
        <div className="menu-list" role="menu" id={id} aria-label={label} onKeyDown={keys}>
          {items.map((item) => {
            const props = {
              className: cx("menu-item", item.danger && "danger"),
              role: item.checked === undefined ? "menuitem" : "menuitemradio",
              "aria-checked": item.checked,
              "data-raw": item.raw ? "" : undefined,
              tabIndex: -1,
              onClick: () => {
                item.onSelect?.();
                close();
              },
            };
            return item.to ? (
              <Link key={item.label} to={item.to} {...props}>{item.label}</Link>
            ) : (
              <button key={item.label} type="button" {...props}>{item.label}</button>
            );
          })}
        </div>
      )}
    </div>
  );
}
