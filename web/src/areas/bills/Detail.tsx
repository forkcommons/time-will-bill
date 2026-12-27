import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "react-router";
import { useSees,
  api, ApiError, Button, Card, ConfirmDelete, DateText, Dialog, ErrorBox, Facts, Form, Grid, LinkButton, Loading, Menu, Money, PageHead, formatMoney,
  Row, Stack, StatTile, t, tn, toFormData, useLive, useMe, useToast, type Field, type Page, type Values,
} from "../../kit";
import { hoursText, invoicesApi, StatusBadge, vatCategories } from "./parts.tsx";
import { useAct } from "./act.ts";
import { Lines } from "./Lines.tsx";
import type { FormContext } from "./context.ts";
import type { InvoiceEinvoice } from "../einvoice/types/index.ts";
import type { Detail, Image as BillImage } from "./types/index.ts";

type Asked = "edit" | "send" | "pay" | "writeOff" | "cancel" | "reissue" | "approval" | "delete" | "stepOne" | null;

const filled = (values: Values) => Object.fromEntries(Object.entries(values).filter(([, v]) => v !== null));

function partyFields({ seller, bill_to }: FormContext): Field[] {
  const buyers = Object.values(bill_to.client_entity_data?.byClient ?? {}).flat();
  const accounts = Object.values(seller.billing_entity_data).flatMap((e) => e.accounts);
  return [
    ...(seller.billing_enabled
      ? ([
          { name: "billing_entity_id", label: t("From"), type: "choice", options: seller.billing_entities.map((e) => ({ value: e.id, label: e.short_name })) },
          { name: "payment_account_id", label: t("Pay to"), type: "choice", options: accounts.map((a) => ({ value: a.id, label: a.label })) },
        ] as Field[])
      : []),
    ...(buyers.length ? ([{ name: "client_entity_id", label: t("Bill to"), type: "choice", options: buyers.map((e) => ({ value: e.id, label: e.legal_name })) }] as Field[]) : []),
  ];
}

/** The approvers, chosen one after the other: that is the order they approve in. */
function AskApproval({ close, ask }: { close: () => void; ask: (ids: number[]) => Promise<void> }) {
  const people = useQuery({ queryKey: ["invoices", "approvers"], queryFn: () => api.get<{ approvers: { id: number; name: string }[] }>("/api/v1/invoice-approvals/approvers") });
  const [chosen, setChosen] = useState<number[]>([]);
  return (
    <Stack>
      <p>{t("They approve one after the other, in the order you tick them.")}</p>
      {people.error && <ErrorBox error={people.error} />}
      {people.data?.approvers.map((person) => (
        <label key={person.id}>
          <input type="checkbox" checked={chosen.includes(person.id)} onChange={() => setChosen((old) => (old.includes(person.id) ? old.filter((x) => x !== person.id) : [...old, person.id]))} />{" "}
          <span data-raw="">{person.name}</span>
          {chosen.includes(person.id) && <span className="muted"> {chosen.indexOf(person.id) + 1}</span>}
        </label>
      ))}
      <Row>
        <Button variant="primary" disabled={!chosen.length} onClick={() => void ask(chosen)}>{t("Request approval")}</Button>
        <Button onClick={close}>{t("Cancel")}</Button>
      </Row>
    </Stack>
  );
}

export default function InvoiceDetail() {
  const sees = useSees();
  const { id } = useParams();
  const base = `${invoicesApi}/${id}`;
  const navigate = useNavigate();
  const { run, error } = useAct();
  const toast = useToast();
  const [asked, setAsked] = useState<Asked>(null);
  const [unlinking, setUnlinking] = useState(false);
  const [sendingElectronic, setSendingElectronic] = useState<"peppol" | "sdi" | null>(null);
  // A printed number the client already has: the program asks before it goes out a second time.
  const [repeat, setRepeat] = useState<{ printed: string; other: string; again: () => Promise<unknown> } | null>(null);
  const query = useQuery({ queryKey: ["invoices", "one", id], queryFn: () => api.get<{ invoice: Detail }>(base) });
  useLive("invoice.", () => void query.refetch());
  // From, Pay to and Bill to are only offered while they can still change.
  const choices = useQuery({
    queryKey: ["invoices", "form", "of", id],
    queryFn: () => api.get<FormContext>(`${invoicesApi}/form-context`, { invoice_id: id }),
    enabled: asked === "edit" && query.data?.invoice.status === "draft",
  });
  const templates = useQuery({
    queryKey: ["invoices", "email-templates"],
    queryFn: () => api.get<Page<{ id: number; name: string }>>("/api/v1/email-templates", { per_page: 100 }),
    enabled: asked === "send",
  });
  const me = useMe();
  // The old "Pay Online" button: the module is on and a payment service is ready.
  const payOnline = useQuery({
    queryKey: ["invoices", "pay", id],
    queryFn: () => api.get<{ gateway: unknown | null }>(`/api/v1/invoices/${encodeURIComponent(id ?? "")}/pay`),
    enabled: me.modules.includes("payment_gateways"),
    retry: false,
  });
  // The e-invoice flags and actions of the bill (Peppol, SDI). A small program without the
  // e-invoice area answers 404: then the bill page shows none of these buttons.
  const einvoice = useQuery({
    queryKey: ["invoices", "einvoice", id],
    queryFn: async () => {
      try {
        return await api.get<InvoiceEinvoice>(`/api/v1/invoices/${id}/einvoice`);
      } catch (problem) {
        if (problem instanceof ApiError && problem.status === 404) return null;
        throw problem;
      }
    },
    enabled: Boolean(id),
    retry: false,
  });
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const bill = query.data.invoice;
  const number = bill.printed_number || bill.invoice_number;
  const draft = bill.status === "draft";
  const issued = ["issued", "sent", "overdue", "paid"].includes(bill.status);
  const money = (value: number) => <Money value={value} currency={bill.currency_code} />;
  const close = () => setAsked(null);
  // What going back to step 1 does to the hours on this draft (old step 1 question).
  const trackedHours = bill.items
    .filter((line) => line.kind === "time")
    .reduce((sum, line) => sum + line.entries.reduce((s, e) => s + e.duration_seconds, 0), 0) / 3600;
  const editedLines = bill.items.filter(
    (line) => line.kind === "time" && (line.description_edited || line.quantity_edited || line.price_edited),
  );

  const then = async (change: () => Promise<unknown>, done: string) => {
    close();
    await run(change, done);
  };
  const go = async (change: () => Promise<{ invoice: { id: number } }>) => {
    close();
    await run(async () => {
      const reply = await change();
      await navigate(`/invoices/${reply.invoice.id}`);
      return reply;
    });
  };
  /** Posts; a refusal because of a repeated printed number becomes a question (`false`: no toast). */
  const numbered = async (path: string, body: Record<string, unknown>, done: string) => {
    try {
      return await api.post(path, body);
    } catch (e) {
      const data = (e instanceof ApiError ? e.data : null) as { reason?: string; number_error?: { printed_number: string; duplicate_of: { invoice_number: string } } } | null;
      if (data?.reason !== "duplicate_printed_number" || !data.number_error) throw e;
      const printed = data.number_error.printed_number;
      setRepeat({ printed, other: data.number_error.duplicate_of.invoice_number, again: () => run(() => api.post(path, { ...body, confirm_duplicate_printed_number: printed }), done) });
      return false;
    }
  };
  const status = (new_status: string) => run(() => numbered(`${base}/status`, { new_status }, t("Status updated")), t("Status updated"));

  const headerFields: Field[] = [
    { name: "issue_date", label: t("Issue date"), type: "date" },
    { name: "due_date", label: t("Due date"), type: "date" },
    { name: "client_name", label: t("Client name"), type: "text" },
    { name: "client_email", label: t("Client email"), type: "text" },
    { name: "client_address", label: t("Client address"), type: "textarea" },
    { name: "buyer_reference", label: t("Buyer reference"), type: "text" },
    { name: "tax_rate", label: t("Tax rate (%)"), type: "number" },
    { name: "tax2_rate", label: t("Second tax rate (%)"), type: "number" },
    { name: "tax2_compound", label: t("The second tax is computed on the first"), type: "switch" },
    { name: "currency_code", label: t("Currency"), type: "text", maxLength: 3 },
    { name: "vat_category", label: t("VAT category"), type: "choice", options: vatCategories() },
    { name: "vat_exemption_reason", label: t("Reason for no VAT"), type: "text" },
    { name: "vat_exemption_code", label: t("Exemption code"), type: "text" },
    { name: "cig", label: t("CIG code (Italy)"), type: "text" },
    { name: "cup", label: t("CUP code (Italy)"), type: "text" },
    { name: "discount_percent", label: t("Discount (%)"), type: "number" },
    { name: "discount_amount", label: t("Discount amount"), type: "number" },
    { name: "printed_number", label: t("Number the client sees"), type: "text" },
    { name: "notes", label: t("Notes"), type: "textarea" },
    { name: "terms", label: t("Terms"), type: "textarea" },
    { name: "attach_receipts", label: t("Attach receipts to the PDF"), type: "switch" },
    { name: "attach_bills", label: t("Attach supplier bills to the PDF"), type: "switch" },
    ...(draft && choices.data ? partyFields(choices.data) : []),
    ...(draft ? [] : ([{ name: "confirm_change", label: t("I know this invoice already went out"), type: "switch" }] as Field[])),
  ];

  const menu = [
    { label: t("Duplicate"), onSelect: () => void go(() => api.post(`${base}/duplicate`)) },
    ...(bill.status === "sent" || bill.status === "overdue" ? [{ label: t("Mark paid"), onSelect: () => setAsked("pay") }, { label: t("Write off"), onSelect: () => setAsked("writeOff") }] : []),
    ...(bill.status === "written_off" ? [{ label: t("Undo write-off"), onSelect: () => void run(() => api.del(`${base}/write-off`), t("Write-off undone")) }] : []),
    ...(issued ? [{ label: t("Cancel and reissue"), onSelect: () => setAsked("reissue") }, { label: t("Cancel invoice"), onSelect: () => setAsked("cancel"), danger: true }] : []),
    ...(draft ? [{ label: t("Request approval"), onSelect: () => setAsked("approval") }, { label: t("Delete draft"), onSelect: () => setAsked("delete"), danger: true }] : []),
  ];

  return (
    <Stack gap="large">
      <PageHead
        title={t("Invoice {number}", { number })}
        back={{ to: "/invoices", label: t("Invoices") }}
        sub={<><span data-raw="">{bill.client_name}</span>{bill.project_name && <> · <span data-raw="">{bill.project_name}</span></>}</>}
        actions={
          <Row>
            {draft && <Button onClick={() => void status("issued")}>{t("Mark as issued")}</Button>}
            {(draft || bill.status === "issued") && <Button onClick={() => void status("sent")}>{t("Mark sent")}</Button>}
            {bill.status !== "cancelled" && <Button variant="primary" onClick={() => setAsked("send")}>{t("Send by email")}</Button>}
            {draft && <Button onClick={() => setAsked("stepOne")}>{t("Back to step 1")}</Button>}
            {sees.prices && <a className="btn" href={`${base}/pdf`} download>{t("PDF")}</a>}
            <a className="btn" href={`${base}/export/csv`} download>{t("CSV")}</a>
            <a className="btn" href={`${base}/export/csv?format=xlsx`} download>{t("Excel")}</a>
            {Boolean(payOnline.data?.gateway) && !["paid", "cancelled", "written_off"].includes(bill.status) && (
              <LinkButton to={`/invoices/${bill.id}/pay`}>{t("Pay Online")}</LinkButton>
            )}
            {sees.prices && einvoice.data && einvoice.data.peppol_recipient_ready && (einvoice.data.peppol_compliant || einvoice.data.peppol_enabled) && (
              <a className="btn" href={`${base}/ubl`} download>{t("Download UBL")}</a>
            )}
            {einvoice.data?.peppol_enabled && (
              <Button disabled={!einvoice.data.peppol_recipient_ready} onClick={() => setSendingElectronic("peppol")}>{t("Send via Peppol")}</Button>
            )}
            {einvoice.data?.sdi_enabled && (
              <Button disabled={!einvoice.data.sdi_recipient_ready} onClick={() => setSendingElectronic("sdi")}>{t("Send via SDI")}</Button>
            )}
            <Button onClick={() => setAsked("edit")}>{t("Edit")}</Button>
            <Menu label={t("More actions")} items={menu} />
          </Row>
        }
      />
      {Boolean(error) && <ErrorBox error={error} />}
      {bill.approval_block && <Card title={t("Waiting for approval")}><p data-raw="">{bill.approval_block}</p></Card>}
      <Grid min={11}>
        <StatTile label={t("Status")} value={<StatusBadge status={bill.is_overdue ? "overdue" : bill.status} />} />
        <StatTile label={t("Total")} value={money(bill.total_amount)} />
        <StatTile label={t("Paid")} value={money(bill.amount_paid)} />
        <StatTile label={t("Outstanding")} tone={bill.is_overdue ? "bad" : "neutral"} value={money(bill.outstanding)} />
      </Grid>
      {bill.overpaid_amount > 0 && <p role="status">{t("Paid more than the bill: {amount}", { amount: formatMoney(bill.overpaid_amount, bill.currency_code) })}</p>}
      <Card>
        <Facts items={[
          [t("Issue date"), <DateText value={bill.issue_date} />],
          [t("Due date"), <DateText value={bill.due_date} />],
          ...(bill.client_email ? [[t("Client email"), <span data-raw="">{bill.client_email}</span>] as [string, React.ReactNode]] : []),
          ...(bill.cancel_reason ? [[t("Cancelled because"), <span data-raw="">{bill.cancel_reason}</span>] as [string, React.ReactNode]] : []),
          ...(bill.written_off_date ? [[t("Written off"), <><DateText value={bill.written_off_date} /> · <span data-raw="">{bill.written_off_reason}</span></>] as [string, React.ReactNode]] : []),
          ...(bill.reissue_of_id ? [[t("Replaces"), <Link to={`/invoices/${bill.reissue_of_id}`}>{t("The cancelled invoice")}</Link>] as [string, React.ReactNode]] : []),
          ...(bill.reissued_as_id ? [[t("Replaced by"), <Link to={`/invoices/${bill.reissued_as_id}`}>{t("The new invoice")}</Link>] as [string, React.ReactNode]] : []),
        ]} />
      </Card>
      <Lines bill={bill} />
      <BillImages bill={bill} />
      <Card title={t("Totals")}>
        <Facts items={[
          [t("Subtotal"), money(bill.subtotal)],
          ...bill.tax_lines.map((row) => [row.kind === "second" ? t("Second tax ({rate}%)", { rate: row.tax_rate }) : t("Tax ({rate}%)", { rate: row.tax_rate }), money(row.tax_amount)] as [string, React.ReactNode]),
          [t("Total"), <strong>{money(bill.total_amount)}</strong>],
        ]} />
      </Card>
      {(bill.notes || bill.terms) && (
        <Card title={t("Notes and terms")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{bill.notes}</p>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{bill.terms}</p>
        </Card>
      )}
      {sees.prices && !draft && bill.status !== "cancelled" && (
        <Card title={t("Private link")}>
          <Stack>
            <p className="muted">{t("Anyone with this link sees this invoice, without an account.")}</p>
            {bill.link && <a href={bill.link.path} target="_blank" rel="noreferrer" data-raw="" style={{ overflowWrap: "anywhere" }}>{`${location.origin}${bill.link.path}`}</a>}
            <Row>
              {!bill.link && <Button onClick={() => void run(() => api.post(`${base}/link`), t("Link made"))}>{t("Make a link")}</Button>}
              {bill.link && <Button onClick={() => void navigator.clipboard?.writeText(`${location.origin}${bill.link!.path}`).then(() => toast(t("Link copied")))}>{t("Copy link")}</Button>}
              {bill.link && <Button variant="danger" onClick={() => setUnlinking(true)}>{t("Switch off")}</Button>}
            </Row>
          </Stack>
        </Card>
      )}
      {bill.emails.length > 0 && (
        <Card title={t("Emails sent")}>
          {bill.emails.map((mail) => (
            <Row key={mail.id} between>
              <span><DateText value={mail.sent_at} /> · <span data-raw="">{mail.recipient_email}</span></span>
              <Button small onClick={() => void run(() => api.post(`${base}/resend-email/${mail.id}`), t("Email sent"))}>{t("Send again")}</Button>
            </Row>
          ))}
        </Card>
      )}
      {bill.sent_copies.length > 0 && (
        <Card title={t("What was sent")}>
          {bill.sent_copies.map((copy) => (
            <Row key={copy.id} between>
              <span><DateText value={copy.created_at} /> · <span data-raw="">{copy.number}</span> · <Money value={copy.total_amount} currency={copy.currency_code} /></span>
              {sees.prices && <a href={`${base}/sent-copies/${copy.id}`} download>{t("PDF")}</a>}
            </Row>
          ))}
        </Card>
      )}

      <Dialog title={t("Edit invoice")} open={asked === "edit"} onClose={close} wide>
        {asked === "edit" && (!draft || choices.data) && (
          <Form
            fields={headerFields}
            values={{ ...bill }}
            onCancel={close}
            noGuard
            onSubmit={async (values) => {
              // Only what was changed goes to the program: an issued invoice refuses the rest.
              const old = bill as unknown as Record<string, unknown>;
              const changed = Object.entries(values).filter(([name, v]) => name === "confirm_change" || String(v ?? "") !== String(old[name] ?? ""));
              const sent = changed.map(([name, v]) => [name, name.endsWith("_id") ? (v ? Number(v) : null) : (v ?? (name.startsWith("discount") ? "0" : ""))]);
              const body = Object.fromEntries(sent) as Record<string, unknown>;
              // An emptied second tax is taken off; a switch is always a yes or no.
              if (body.tax2_rate === "") Object.assign(body, { tax2_rate: null, tax2_none: true });
              await api.patch(base, body);
              await then(async () => undefined, t("Invoice saved"));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Send by email")} open={asked === "send"} onClose={close}>
        {asked === "send" && (
          <Form
            fields={[
              { name: "recipient_email", label: t("To"), type: "text", required: true },
              { name: "email_template_id", label: t("E-mail template"), type: "choice", options: (templates.data?.items ?? []).map((x) => ({ value: String(x.id), label: x.name })), help: t("Empty: the usual text.") },
              { name: "subject", label: t("Subject"), type: "text", help: t("Empty: the usual subject.") },
              { name: "custom_message", label: t("Message"), type: "textarea" },
            ]}
            values={{ recipient_email: bill.client_email }}
            submitLabel={t("Send")}
            onCancel={close}
            noGuard
            onSubmit={async (values) => {
              const body = filled(values);
              if (body.email_template_id !== undefined) body.email_template_id = Number(body.email_template_id);
              const sent = await numbered(`${base}/send-email`, body, t("Email sent"));
              close();
              if (sent) await run(async () => sent, t("Email sent"));
            }}
          />
        )}
      </Dialog>
      <Dialog title={t("Mark paid")} open={asked === "pay"} onClose={close}>
        {asked === "pay" && (
          <Form
            fields={[
              { name: "payment_date", label: t("Paid on"), type: "date" },
              { name: "payment_method", label: t("Method"), type: "text" },
              { name: "payment_reference", label: t("Reference"), type: "text" },
            ]}
            submitLabel={t("Mark paid")}
            onCancel={close}
            noGuard
            onSubmit={(values) => then(() => api.post(`${base}/status`, { ...filled(values), new_status: "paid" }), t("Status updated"))}
          />
        )}
      </Dialog>
      {(["writeOff", "cancel", "reissue"] as const).map((kind) => {
        const title = { writeOff: t("Write off"), cancel: t("Cancel invoice"), reissue: t("Cancel and reissue") }[kind];
        const text = {
          writeOff: t("The invoice is no longer counted as owed. This can be undone."),
          cancel: t("The invoice is cancelled and its work becomes unbilled again."),
          reissue: t("The invoice is cancelled and copied into a new draft with the same work."),
        }[kind];
        return (
          <Dialog key={kind} title={title} open={asked === kind} onClose={close}>
            {asked === kind && (
              <Stack>
                <p>{text}</p>
                <Form
                  fields={[
                    { name: "reason", label: t("Reason"), type: "textarea", required: true },
                    ...(kind === "writeOff" ? ([{ name: "date", label: t("Date"), type: "date" }] as Field[]) : []),
                  ]}
                  submitLabel={title}
                  onCancel={close}
                  noGuard
                  onSubmit={(values) =>
                    kind === "reissue"
                      ? go(() => api.post(`${base}/reissue`, filled(values)))
                      : then(() => api.post(`${base}/${kind === "writeOff" ? "write-off" : "cancel"}`, filled(values)), t("Status updated"))
                  }
                />
              </Stack>
            )}
          </Dialog>
        );
      })}
      <Dialog title={t("Back to step 1?")} open={asked === "stepOne"} onClose={close}>
        {asked === "stepOne" && (
          <Stack>
            <p>{t("{hours} h on this draft go back to Unbilled and are collected again from the new period and projects.", { hours: hoursText(trackedHours) })}</p>
            {editedLines.length > 0 ? (
              <>
                <p>
                  {tn(
                    "Hours lines are rebuilt: your edits to {num} line are lost:",
                    "Hours lines are rebuilt: your edits to {num} lines are lost:",
                    editedLines.length,
                    { num: editedLines.length },
                  )}
                </p>
                <ul>
                  {editedLines.map((line) => (
                    <li key={line.id}><span data-raw="">{line.description.length > 80 ? `${line.description.slice(0, 77)}...` : line.description}</span></li>
                  ))}
                </ul>
              </>
            ) : (
              <p>{t("Hours lines are rebuilt.")}</p>
            )}
            <p>{t("Lines you added by hand stay. Non-billable marks stay.")}</p>
            <p>{t("Entries you took off with × are collected again if they fall in the new period.")}</p>
            <p>{t("With another period or other projects, expenses and costs are collected again too; cost lines are rebuilt.")}</p>
            <Row>
              <Button onClick={close}>{t("Stay on the draft")}</Button>
              <LinkButton to={`/invoices/${bill.id}/step-1`} variant="primary">{t("Back to step 1")}</LinkButton>
            </Row>
          </Stack>
        )}
      </Dialog>
      <Dialog title={t("Request approval")} open={asked === "approval"} onClose={close}>
        {asked === "approval" && <AskApproval close={close} ask={(approvers) => then(() => api.post(`${base}/request-approval`, { approvers }), t("Approval requested"))} />}
      </Dialog>
      <Dialog title={t("Number already used")} open={repeat !== null} onClose={() => setRepeat(null)}>
        {repeat && (
          <Stack>
            <p>{t("This client already has invoice {other} with the number {printed}. Send it out with the same number anyway?", { other: repeat.other, printed: repeat.printed })}</p>
            <Row>
              <Button variant="primary" onClick={() => { const again = repeat.again; setRepeat(null); void again(); }}>{t("Use the number anyway")}</Button>
              <Button onClick={() => setRepeat(null)}>{t("Cancel")}</Button>
            </Row>
          </Stack>
        )}
      </Dialog>
      <ConfirmDelete
        open={asked === "delete"}
        title={t("Delete draft")}
        lost={t("Invoice {number} is removed. Its work becomes unbilled again.", { number })}
        onClose={close}
        onDelete={async () => {
          await api.post(`${base}/delete`);
          await navigate("/invoices");
        }}
      />
      <ConfirmDelete
        open={unlinking}
        title={t("Switch off the link")}
        lost={t("Anyone with this link can no longer open the invoice.")}
        label={t("Switch off")}
        onClose={() => setUnlinking(false)}
        onDelete={async () => {
          await api.del(`${base}/link`);
          setUnlinking(false);
          await run(async () => undefined, t("Link switched off"));
        }}
      />
      <Dialog
        title={sendingElectronic === "peppol" ? t("Send via Peppol") : t("Send via SDI")}
        open={sendingElectronic !== null}
        onClose={() => setSendingElectronic(null)}
      >
        {sendingElectronic && (
          <Stack>
            <p>{sendingElectronic === "peppol" ? t("Send this invoice via Peppol?") : t("Send this invoice via SDI?")}</p>
            <Row>
              <Button
                variant="primary"
                onClick={() => {
                  const kind = sendingElectronic;
                  setSendingElectronic(null);
                  void run(async () => {
                    const reply = await api.post(`${base}/send-${kind}`, {});
                    await einvoice.refetch();
                    return reply;
                  }, kind === "peppol" ? t("Invoice sent via Peppol") : t("Invoice sent via SDI"));
                }}
              >
                {t("Send")}
              </Button>
              <Button onClick={() => setSendingElectronic(null)}>{t("Cancel")}</Button>
            </Row>
          </Stack>
        )}
      </Dialog>
    </Stack>
  );
}


/** Decorative pictures placed on the bill's pages (positions in millimetres). */
function BillImages({ bill }: { bill: Detail }) {
  const base = `${invoicesApi}/${bill.id}`;
  const { run, error } = useAct();
  const [uploading, setUploading] = useState(false);
  const [deletingPicture, setDeletingPicture] = useState<BillImage | null>(null);
  const images = useQuery({
    queryKey: ["invoices", "images", bill.id],
    queryFn: () => api.get<{ images: BillImage[] }>(`${base}/images`),
  });
  const rows = images.data?.images ?? [];
  return (
    <Card
      title={t("Pictures on the bill")}
      actions={<Button small onClick={() => setUploading(true)}>{t("Add a picture")}</Button>}
    >
      <Stack>
        {Boolean(error) && <ErrorBox error={error} />}
        {!rows.length && <p className="muted">{t("No pictures yet. They print on the bill at the place you set, in millimetres from the top left.")}</p>}
        {rows.map((picture) => (
          <Row key={picture.id} between>
            <span>
              <a href={`${base}/images/${picture.id}/base64`} target="_blank" rel="noreferrer" data-raw="">{picture.original_filename}</a>
              {" · "}
              {t("Place {x} × {y} mm", { x: picture.position_x, y: picture.position_y })}
              {picture.width !== null && <> · {t("Width {w} mm", { w: picture.width })}</>}
            </span>
            <Button small variant="danger" onClick={() => setDeletingPicture(picture)}>{t("Delete")}</Button>
          </Row>
        ))}
      </Stack>
      <ConfirmDelete
        open={deletingPicture !== null}
        title={t("Delete picture")}
        lost={t("The picture {name} is removed from this bill.", { name: deletingPicture?.original_filename ?? "" })}
        onClose={() => setDeletingPicture(null)}
        onDelete={async () => {
          if (!deletingPicture) return;
          await api.post(`${base}/images/${deletingPicture.id}/delete`);
          setDeletingPicture(null);
          await run(async () => undefined, t("Picture removed"));
        }}
      />
      <Dialog title={t("Add a picture")} open={uploading} onClose={() => setUploading(false)}>
        {uploading && (
          <Form
            fields={[
              { name: "file", label: t("Picture"), type: "file", required: true, accept: ".png,.jpg,.jpeg,.gif,.webp" },
              { name: "position_x", label: t("From the left (mm)"), type: "number" },
              { name: "position_y", label: t("From the top (mm)"), type: "number" },
              { name: "width", label: t("Width (mm)"), type: "number", help: t("Empty: the picture keeps its own size.") },
              { name: "height", label: t("Height (mm)"), type: "number", help: t("Empty: the picture keeps its own size.") },
              { name: "opacity", label: t("Opacity"), type: "number", help: t("1 is solid, 0.5 is half see-through.") },
              { name: "z_index", label: t("Layer"), type: "number", help: t("A higher layer is drawn on top.") },
            ]}
            values={{ position_x: 0, position_y: 0, opacity: 1, z_index: 0 }}
            submitLabel={t("Add")}
            onCancel={() => setUploading(false)}
            noGuard
            onSubmit={async (values) => {
              await api.post(`${base}/images`, toFormData(values));
              setUploading(false);
              await run(async () => undefined, t("Picture added"));
            }}
          />
        )}
      </Dialog>
    </Card>
  );
}
