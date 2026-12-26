import { useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Form,
  LinkButton,
  Loading,
  Money,
  PageHead,
  Stack,
  t,
  toFormData,
  useCan,
  useToast,
  type Values,
} from "../../kit";
import type { Choices } from "../expenses/types/index.ts";
import type { TimerPageProject } from "../time/types/index.ts";
import type {
  Action,
  ChatReply,
  ConfirmResult,
  ContextReply,
  NotesReply,
  ReadReceiptReply,
  SuggestReply,
  SuggestionItem,
} from "./types/index.ts";

function confidenceTone(level: string): "good" | "warn" | "neutral" {
  if (level === "high") return "good";
  if (level === "medium") return "warn";
  return "neutral";
}

function confidenceWord(level: string): string {
  if (level === "high") return t("High");
  if (level === "medium") return t("Medium");
  return t("Low");
}

function ChatCard({ initial }: { initial: ContextReply }) {
  const toast = useToast();
  const [lines, setLines] = useState<{ role: "user" | "assistant"; content: string }[]>([]);
  const [actions, setActions] = useState<Action[]>([]);
  const [prompt, setPrompt] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [preview, setPreview] = useState(initial.context);

  const send = async () => {
    const text = prompt.trim();
    if (!text || busy) return;
    setError(null);
    setBusy(true);
    const history = lines.map((line) => ({ role: line.role, content: line.content }));
    setLines((old) => [...old, { role: "user", content: text }]);
    setPrompt("");
    try {
      const reply = await api.post<ChatReply>("/api/ai/chat", { prompt: text, history });
      setLines((old) => [...old, { role: "assistant", content: reply.reply }]);
      setActions(reply.actions ?? []);
      if (reply.context_preview) setPreview(reply.context_preview);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const confirm = async (action: Action, index: number) => {
    try {
      const result = await api.post<ConfirmResult>("/api/ai/actions/confirm", { action });
      toast(t("Action completed: {type}", { type: result.type }));
      setActions((old) => old.filter((_, i) => i !== index));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  return (
    <Card title={t("Ask the AI helper")}>
      <Stack>
        {!lines.length && <p className="muted">{t("Ask about your tracked work, summaries, gaps and next actions.")}</p>}
        {lines.map((line, index) => (
          <div key={index} className="field">
            <strong>{line.role === "user" ? t("You") : t("AI Helper")}</strong>
            <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{line.content}</p>
          </div>
        ))}
        {error !== null && <ErrorBox error={error} />}
        <label className="field">
          <span>{t("Your question")}</span>
          <textarea
            rows={3}
            value={prompt}
            onChange={(e) => setPrompt(e.target.value)}
            placeholder={t("Ask: What did I work on this week?")}
          />
        </label>
        <div className="row">
          <Button variant="primary" disabled={busy || !prompt.trim()} onClick={() => void send()}>
            {busy ? t("Thinking...") : t("Send")}
          </Button>
        </div>
        {actions.map((action, index) => (
          <Card key={`${action.type}-${index}`} title={action.label ?? t("Proposed action")}>
            <Stack gap="small">
              <pre data-raw="" style={{ whiteSpace: "pre-wrap", overflow: "auto", margin: 0 }}>
                {JSON.stringify(action.payload, null, 2)}
              </pre>
              <div>
                <Button small variant="primary" onClick={() => void confirm(action, index)}>
                  {t("Confirm")}
                </Button>
              </div>
            </Stack>
          </Card>
        ))}
        <Card title={t("Context included")}>
          <details>
            <summary>{t("Show the context sent with a question")}</summary>
            <pre data-raw="" style={{ whiteSpace: "pre-wrap", overflow: "auto" }}>
              {JSON.stringify(preview, null, 2)}
            </pre>
          </details>
        </Card>
      </Stack>
    </Card>
  );
}

function SuggestionsCard() {
  const toast = useToast();
  const [rich, setRich] = useState<SuggestionItem[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [selected, setSelected] = useState<SuggestionItem | null>(null);
  const [error, setError] = useState<unknown>(null);
  const initial = useQuery({
    queryKey: ["ai", "suggest"],
    queryFn: () => api.get<SuggestReply>("/api/ai/suggest"),
  });
  const items = rich ?? initial.data?.suggestions ?? [];

  const refresh = async () => {
    setBusy(true);
    setError(null);
    try {
      const reply = await api.get<SuggestReply>("/api/ai/suggest", { rich: true });
      setRich(reply.suggestions);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };

  const run = async (action: Action) => {
    try {
      const result = await api.post<ConfirmResult>("/api/ai/actions/confirm", { action });
      toast(t("Action completed: {type}", { type: result.type }));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  return (
    <Card
      title={t("Suggested for you")}
      actions={
        <Button small disabled={busy} onClick={() => void refresh()}>
          {busy ? t("Loading...") : t("Refresh suggestions")}
        </Button>
      }
    >
      <Stack>
        {initial.error !== null && rich === null && <ErrorBox error={initial.error} retry={() => void initial.refetch()} />}
        {error !== null && <ErrorBox error={error} />}
        {!initial.isPending && !items.length && !error && (
          <p className="muted">{t("No suggestions yet — track some time first")}</p>
        )}
        {items.length > 0 && (
          <div className="row">
            {items.map((item, index) => (
              <Button key={`${item.project_id ?? "p"}-${item.task_id ?? "t"}-${index}`} small onClick={() => setSelected(item)}>
                <Badge tone={confidenceTone(item.confidence)}>{confidenceWord(item.confidence)}</Badge>
                <Data>{item.project_name ?? "—"}</Data>
                {item.task_name ? (
                  <>
                    <span aria-hidden="true">·</span> <Data>{item.task_name}</Data>
                  </>
                ) : null}
                {item.source === "ai" ? <span aria-hidden="true">✦</span> : null}
              </Button>
            ))}
          </div>
        )}
        {selected && (
          <Card title={t("Time entry from suggestion")}>
            <Stack>
              <Facts
                items={[
                  [t("Project"), <Data>{selected.project_name ?? "—"}</Data>],
                  [t("Task"), <Data>{selected.task_name ?? "—"}</Data>],
                  [t("Notes"), <Data>{selected.notes || "—"}</Data>],
                  [t("Tags"), <Data>{selected.tags || "—"}</Data>],
                  [t("Billable"), <Data>{selected.billable ? t("Yes") : t("No")}</Data>],
                ]}
              />
              <p className="muted">{t("Nothing is saved until you choose one of these actions.")}</p>
              <div className="row">
                <Button
                  variant="primary"
                  onClick={() =>
                    void run({
                      type: "start_timer",
                      label: t("Start Timer"),
                      payload: {
                        project_id: selected.project_id,
                        task_id: selected.task_id,
                        notes: selected.notes,
                      },
                    })
                  }
                >
                  {t("Start Timer")}
                </Button>
                <Button
                  onClick={() =>
                    void run({
                      type: "create_time_entry",
                      label: t("Add Time Entry"),
                      payload: {
                        project_id: selected.project_id,
                        task_id: selected.task_id,
                        notes: selected.notes,
                        tags: selected.tags,
                        billable: selected.billable,
                        duration_minutes: 60,
                      },
                    })
                  }
                >
                  {t("Add Time Entry")}
                </Button>
              </div>
            </Stack>
          </Card>
        )}
      </Stack>
    </Card>
  );
}

function NotesCard() {
  const [projectId, setProjectId] = useState("");
  const [notes, setNotes] = useState("");
  const [ghost, setGhost] = useState("");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const projects = useQuery({
    queryKey: ["ai", "timer-projects"],
    queryFn: () => api.get<{ projects: Pick<TimerPageProject, "id" | "name">[] }>("/api/v1/timer/projects"),
  });
  const suggestions = useQuery({
    queryKey: ["ai", "notes", projectId],
    queryFn: () => api.get<NotesReply>("/api/timer/notes-suggestions", projectId ? { project_id: projectId } : {}),
  });

  useEffect(() => {
    return () => {
      if (timer.current) clearTimeout(timer.current);
    };
  }, []);

  const change = (value: string) => {
    setNotes(value);
    setGhost("");
    if (timer.current) clearTimeout(timer.current);
    if (value.length < 3) return;
    timer.current = setTimeout(() => {
      timer.current = null;
      void api
        .get<SuggestReply>("/api/ai/suggest", { q: value })
        .then((reply) => {
          const match = reply.suggestions
            .map((s) => s.notes)
            .find((text) => text.length > value.length && text.toLowerCase().startsWith(value.toLowerCase()));
          setGhost(match ? match.slice(value.length) : "");
        })
        .catch(() => setGhost(""));
    }, 400);
  };

  const keys = (event: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (!ghost) return;
    if (event.key === "Tab" || event.key === "ArrowRight") {
      if (event.key === "ArrowRight") {
        const end = notes.length;
        if (event.currentTarget.selectionStart !== end || event.currentTarget.selectionEnd !== end) return;
      }
      event.preventDefault();
      const next = notes + ghost;
      setNotes(next);
      setGhost("");
    } else if (event.key === "Escape") {
      event.stopPropagation();
      setGhost("");
    }
  };

  const choices = suggestions.data?.suggestions ?? [];
  return (
    <Card title={t("Notes autocomplete")}>
      <Stack>
        <label className="field">
          <span>{t("Project for note suggestions")}</span>
          <select
            aria-label={t("Project for note suggestions")}
            data-raw=""
            value={projectId}
            onChange={(e) => setProjectId(e.target.value)}
          >
            <option value="">{t("All projects")}</option>
            {(projects.data?.projects ?? []).map((project) => (
              <option key={project.id} value={String(project.id)}>
                {project.name}
              </option>
            ))}
          </select>
        </label>
        <label className="field">
          <span>{t("Time entry notes")}</span>
          <div style={{ position: "relative", inlineSize: "100%" }}>
            <textarea
              rows={3}
              value={notes}
              onChange={(e) => change(e.target.value)}
              onKeyDown={keys}
              onBlur={() => setGhost("")}
              placeholder={t("Write notes for a time entry")}
              style={{ background: "transparent", position: "relative", zIndex: 1 }}
            />
            <div
              aria-hidden="true"
              style={{
                position: "absolute",
                inset: 1,
                padding: "0.4rem 0.65rem",
                font: "inherit",
                whiteSpace: "pre-wrap",
                overflowWrap: "break-word",
                pointerEvents: "none",
                color: "transparent",
                zIndex: 2,
              }}
            >
              <span style={{ visibility: "hidden" }}>{notes}</span>
              <span style={{ color: "var(--muted)" }}>{ghost}</span>
            </div>
          </div>
          <span className="help">{t("Start typing to see a suggestion. Press Tab or the right arrow to take it, Escape to dismiss it.")}</span>
        </label>
        {choices.length > 0 && (
          <div className="row">
            {choices.slice(0, 8).map((text) => (
              <Button key={text} small onClick={() => change(text)}>
                <Data>{text.length > 48 ? `${text.slice(0, 47)}…` : text}</Data>
              </Button>
            ))}
          </div>
        )}
      </Stack>
    </Card>
  );
}

interface Scanned {
  reply: ReadReceiptReply;
  file: File | null;
}

function ReceiptCard() {
  const toast = useToast();
  const navigate = useNavigate();
  const client = useQueryClient();
  const [scanned, setScanned] = useState<Scanned | null>(null);
  const [busy, setBusy] = useState(false);
  const choices = useQuery({
    queryKey: ["ai", "expense-choices"],
    queryFn: () => api.get<Choices>("/api/v1/expenses/choices"),
    enabled: scanned !== null,
  });

  const read = async (values: Values) => {
    setBusy(true);
    try {
      const file = values.receipt_file instanceof File ? values.receipt_file : null;
      const text = String(values.text ?? "").trim();
      if (!file && !text) {
        const message = t("Choose a picture of the receipt, or paste its text.");
        throw new ApiError(422, message, "", { receipt_file: message, text: message });
      }
      let reply: ReadReceiptReply;
      if (file) {
        const form = new FormData();
        form.append("receipt_file", file);
        reply = await api.post<ReadReceiptReply>("/api/v1/ai/read-receipt", form);
      } else {
        reply = await api.post<ReadReceiptReply>("/api/v1/ai/read-receipt", { text });
      }
      setScanned({ reply, file });
      toast(t("Receipt read. Check the guess before you save an expense."));
    } finally {
      setBusy(false);
    }
  };

  const create = async (values: Values) => {
    const body = scanned?.file ? toFormData({ ...values, receipt_file: scanned.file }) : values;
    const reply = await api.post<{ expense: { id: number } }>("/api/v1/expenses", body);
    await client.invalidateQueries({ queryKey: ["ai"] });
    toast(t("Expense created successfully"));
    await navigate(`/expenses/${reply.expense.id}`);
  };

  const suggestions = scanned?.reply.suggestions;
  const data = scanned?.reply.receipt_data;
  const categories = choices.data?.categories ?? [];
  return (
    <Card title={t("Read a receipt")}>
      <Stack>
        <p>{t("Send a picture of a receipt or paste its text to the chosen AI service. The answer is only a guess until you save the expense.")}</p>
        {!scanned && (
          <Form
            fields={[
              {
                name: "receipt_file",
                label: t("Receipt picture"),
                type: "file",
                accept: ".png,.jpg,.jpeg,.gif,.webp",
                help: t("PNG, JPG, GIF or WEBP. You may paste the text below instead."),
              },
              {
                name: "text",
                label: t("Receipt text"),
                type: "textarea",
                help: t("Paste the text of the receipt when you have no picture."),
              },
            ]}
            submitLabel={busy ? t("Reading...") : t("Read Receipt")}
            onSubmit={read}
          />
        )}
        {scanned && suggestions && data && (
          <>
            <Card
              title={t("Receipt guess")}
              actions={
                <Button small onClick={() => setScanned(null)}>
                  {t("Read another receipt")}
                </Button>
              }
            >
              <Stack>
                <p className="muted">{t("Check these details. Nothing is saved until you click Create Expense.")}</p>
                <Facts
                  items={[
                    [t("Vendor"), <Data>{suggestions.vendor ?? "—"}</Data>],
                    [t("Date"), <DateText value={suggestions.expense_date} />],
                    [t("Total"), <Money value={suggestions.amount} />],
                    [t("Tax"), <Money value={suggestions.tax_amount} />],
                    [t("Currency"), <Data>{data.currency}</Data>],
                  ]}
                />
                {data.items.length > 0 && (
                  <ul>
                    {data.items.map((item, index) => (
                      <li key={`${item.description}-${index}`}>
                        <Data>{item.description}</Data> — <Money value={item.amount} />
                      </li>
                    ))}
                  </ul>
                )}
              </Stack>
            </Card>
            {choices.isPending && <Loading />}
            {choices.error && <ErrorBox error={choices.error} retry={() => void choices.refetch()} />}
            {choices.data && (
              <Card title={t("Create Expense from the guess")}>
                <Form
                  fields={[
                    { name: "title", label: t("Title"), type: "text", required: true, maxLength: 200 },
                    categories.length
                      ? {
                          name: "category",
                          label: t("Category"),
                          type: "choice",
                          required: true,
                          options: categories.map((value) => ({ value, label: value })),
                        }
                      : { name: "category", label: t("Category"), type: "text", required: true },
                    { name: "expense_date", label: t("Expense Date"), type: "date", required: true },
                    { name: "amount", label: t("Amount"), type: "money", required: true },
                    { name: "tax_amount", label: t("Tax Amount"), type: "money" },
                    { name: "currency_code", label: t("Currency"), type: "text", maxLength: 3 },
                    { name: "vendor", label: t("Vendor"), type: "text", maxLength: 200 },
                  ]}
                  values={{
                    title: suggestions.title ?? "",
                    category: categories[0] ?? "",
                    expense_date: suggestions.expense_date ?? "",
                    amount: suggestions.amount ?? "",
                    tax_amount: suggestions.tax_amount ?? "",
                    currency_code: suggestions.currency_code ?? "EUR",
                    vendor: suggestions.vendor ?? "",
                  }}
                  submitLabel={t("Create Expense")}
                  onCancel={() => setScanned(null)}
                  onSubmit={create}
                />
              </Card>
            )}
          </>
        )}
      </Stack>
    </Card>
  );
}

export default function AiAssistant() {
  const can = useCan();
  const context = useQuery({
    queryKey: ["ai", "context"],
    queryFn: () => api.get<ContextReply>("/api/ai/context-preview"),
    retry: false,
  });
  if (context.isPending) return <Loading />;
  if (context.error && !context.data) {
    const code = context.error instanceof ApiError ? context.error.code : "";
    if (code === "ai_disabled") {
      return (
        <Stack gap="large">
          <PageHead title={t("AI Helper")} sub={t("Ask about your tracked work, get suggestions and read receipts")} />
          <Card title={t("The AI helper is off")}>
            <Stack>
              <p>{t("An administrator turns it on in the AI settings. Until then no question is sent to any service.")}</p>
              {can("manage_settings") && (
                <div>
                  <LinkButton to="/settings/ai" variant="primary">
                    {t("AI settings")}
                  </LinkButton>
                </div>
              )}
            </Stack>
          </Card>
        </Stack>
      );
    }
    return <ErrorBox error={context.error} retry={() => void context.refetch()} />;
  }
  if (!context.data) return <Loading />;
  const provider = context.data.provider;
  const local = provider.base_url.includes("127.0.0.1") || provider.base_url.includes("localhost");
  return (
    <Stack gap="large">
      <PageHead title={t("AI Helper")} sub={t("Ask about your tracked work, get suggestions and read receipts")} />
      <Card title={t("Where your text goes")}>
        <Stack gap="small">
          {local ? (
            <p>{t("Your question and context go to the AI service on this computer ({address}). They do not leave this computer.", { address: provider.base_url })}</p>
          ) : (
            <p>{t("Your question and context go to {provider} at {address}. They leave this computer.", { provider: provider.provider, address: provider.base_url })}</p>
          )}
          <p>
            {t("Model:")} <Data>{provider.model || "—"}</Data>
          </p>
        </Stack>
      </Card>
      <ChatCard initial={context.data} />
      <SuggestionsCard />
      <NotesCard />
      <ReceiptCard />
    </Stack>
  );
}
