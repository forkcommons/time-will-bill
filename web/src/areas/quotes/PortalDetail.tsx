import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Badge, Button, Card, DateText, Dialog, ErrorBox, Facts, Form, Loading, Money, Num, PageHead, Row, Stack, t,
  useToast, type Values,
} from "../../kit";
import { itemText, portalApi, StatusBadge } from "./parts.tsx";
import type { PortalQuote, QuoteAttachment } from "./types/index.ts";

function SignaturePad({ onChange }: { onChange: (value: string | null) => void }) {
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const drawing = useRef(false);
  const clear = () => {
    const element = canvas.current;
    if (!element) return;
    const context = element.getContext("2d");
    if (!context) return;
    context.clearRect(0, 0, element.width, element.height);
    onChange(null);
  };
  const position = (event: React.PointerEvent<HTMLCanvasElement>) => {
    const element = canvas.current;
    if (!element) return { x: 0, y: 0 };
    const rect = element.getBoundingClientRect();
    return { x: ((event.clientX - rect.left) / rect.width) * element.width, y: ((event.clientY - rect.top) / rect.height) * element.height };
  };
  return (
    <Stack gap="small">
      <canvas
        ref={canvas}
        width={480}
        height={160}
        role="img"
        aria-label={t("Signature")}
        style={{ width: "100%", height: "10rem", background: "var(--surface)", border: "1px solid var(--field-line)", borderRadius: "var(--radius)", touchAction: "none" }}
        onPointerDown={(event) => {
          drawing.current = true;
          const context = canvas.current?.getContext("2d");
          if (!context) return;
          const point = position(event);
          context.strokeStyle = "#111111";
          context.lineWidth = 2;
          context.beginPath();
          context.moveTo(point.x, point.y);
          event.currentTarget.setPointerCapture(event.pointerId);
        }}
        onPointerMove={(event) => {
          if (!drawing.current) return;
          const context = canvas.current?.getContext("2d");
          if (!context) return;
          const point = position(event);
          context.lineTo(point.x, point.y);
          context.stroke();
        }}
        onPointerUp={() => {
          drawing.current = false;
          const element = canvas.current;
          if (element) onChange(element.toDataURL("image/png"));
        }}
        onPointerLeave={() => { drawing.current = false; }}
      />
      <div><Button small onClick={clear}>{t("Clear")}</Button></div>
    </Stack>
  );
}

export default function ClientPortalQuote() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const base = `${portalApi}/${encodeURIComponent(id)}`;
  const query = useQuery({
    queryKey: ["quotes", "portal", id],
    queryFn: () => api.get<{ quote: PortalQuote; attachments: QuoteAttachment[] }>(base),
  });
  const [error, setError] = useState<unknown>(null);
  const [signature, setSignature] = useState<string | null>(null);
  const [rejectOpen, setRejectOpen] = useState(false);

  if (!query.data) {
    return (
      <Stack gap="large">
        <PageHead title={t("Quote Details")} back={{ to: "/client-portal/quotes", label: t("Quotes") }} />
        {query.error ? <ErrorBox error={query.error} /> : <Loading />}
      </Stack>
    );
  }
  const { quote, attachments } = query.data;
  const money = (value: number | null) => <Money value={value} currency={quote.currency_code} />;
  const rate = (value: number | null) => <Money value={value} currency={quote.currency_code} rate />;
  const canAct = (quote.status === "draft" || quote.status === "sent") && !quote.is_expired;

  const act = async (work: () => Promise<unknown>, done: string) => {
    setError(null);
    try {
      await work();
      await client.invalidateQueries({ queryKey: ["quotes", "portal"] });
      await query.refetch();
      toast(done);
      return true;
    } catch (problem) {
      setError(problem);
      return false;
    }
  };

  const accept = () => act(() => api.post(`${base}/accept`, {}), t("Quote accepted successfully. We will contact you shortly."));
  const sign = async (values: Values) => {
    setError(null);
    if (!signature) {
      setError(new Error(t("A signature is required to accept this quote.")));
      return;
    }
    await act(
      () => api.post(`${base}/sign`, { signature_data: signature, signed_by_name: values.signed_by_name, signed_by_email: values.signed_by_email }),
      t("Quote signed and accepted."),
    );
  };
  const reject = async (values: Values) => {
    const ok = await act(() => api.post(`${base}/reject`, { reason: values.reason }), t("Quote rejected. We appreciate your feedback."));
    if (ok) {
      setRejectOpen(false);
      await navigate("/client-portal/quotes");
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={quote.title}
        raw
        sub={<span data-raw="">{quote.quote_number}</span>}
        back={{ to: "/client-portal/quotes", label: t("Quotes") }}
      />
      {Boolean(error) && <ErrorBox error={error} />}
      <Card title={t("Quote Details")}>
        <Stack>
          <Facts
            items={[
              [t("Status"), <StatusBadge key="s" status={quote.status} />],
              [t("Date"), <DateText key="d" value={quote.created_at} />],
              [t("Valid Until"), <DateText key="v" value={quote.valid_until} />],
              [t("Amount"), money(quote.total_amount)],
              [t("Payment Terms"), <span key="p" data-raw="">{quote.payment_terms ?? "—"}</span>],
            ]}
          />
          {quote.is_expired && <p className="muted">{t("This quote has expired.")}</p>}
          {quote.description && <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{quote.description}</p>}
          {quote.items.length > 0 && (
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Description")}</th>
                    <th scope="col" className="end">{t("Quantity")}</th>
                    <th scope="col" className="end">{t("Unit Price")}</th>
                    <th scope="col" className="end">{t("Total")}</th>
                  </tr>
                </thead>
                <tbody>
                  {quote.items.map((item) => (
                    <tr key={item.id}>
                      <td data-label={t("Description")}><span data-raw="">{itemText(item)}</span></td>
                      <td data-label={t("Quantity")} className="end"><Num value={item.quantity} decimals={2} /></td>
                      <td data-label={t("Unit Price")} className="end">{rate(item.unit_price)}</td>
                      <td data-label={t("Total")} className="end">{money(item.total_amount)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          <Stack gap="small">
            <Row between><span>{t("Subtotal")}</span><span>{money(quote.subtotal)}</span></Row>
            {quote.tax_rate > 0 && (
              <Row between>
                <span>{t("Tax")} <span data-fmt="">({quote.tax_rate}%)</span></span>
                <span>{money(quote.tax_amount)}</span>
              </Row>
            )}
            <Row between><strong>{t("Total")}</strong><strong>{money(quote.total_amount)}</strong></Row>
          </Stack>
          {quote.terms && (
            <div>
              <h3>{t("Terms & Conditions")}</h3>
              <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{quote.terms}</p>
            </div>
          )}
          {attachments.length > 0 && (
            <div>
              <h3>{t("Attachments")}</h3>
              <Stack gap="small">
                {attachments.map((attachment) => (
                  <Row key={attachment.id} between>
                    <span data-raw="">{attachment.original_filename}</span>
                    <a className="btn small" href={attachment.download_url} download>{t("Download")}</a>
                  </Row>
                ))}
              </Stack>
            </div>
          )}
        </Stack>
      </Card>
      {quote.is_signed && (
        <Card title={t("Signed")}>
          <Stack gap="small">
            <p>
              <span data-raw="">{quote.signed_by_name ?? ""}</span> · <DateText value={quote.signed_at} />
            </p>
            {quote.signature_data && <img src={quote.signature_data} alt={t("Signature")} style={{ maxHeight: "6rem", border: "1px solid var(--line)", borderRadius: "var(--radius)", background: "var(--surface)" }} />}
          </Stack>
        </Card>
      )}
      {canAct && (
        <Card title={t("Sign & Accept")}>
          <Stack>
            <p className="muted">{t("Sign below to accept the quote, or accept it without a signature.")}</p>
            <SignaturePad onChange={setSignature} />
            <Form
              fields={[
                { name: "signed_by_name", label: t("Full name"), type: "text", required: true },
                { name: "signed_by_email", label: t("Email"), type: "text" },
              ]}
              values={{ signed_by_name: quote.signed_by_name ?? quote.client_name, signed_by_email: quote.signed_by_email ?? quote.client_email ?? "" }}
              submitLabel={t("Sign & Accept")}
              onCancel={() => { setSignature(null); }}
              cancelLabel={t("Clear Signature")}
              onSubmit={sign}
            />
            <Row>
              <Button onClick={() => void accept()}>{t("Accept Quote")}</Button>
              <Button variant="danger" onClick={() => setRejectOpen(true)}>{t("Reject Quote")}</Button>
            </Row>
          </Stack>
        </Card>
      )}
      {!canAct && (quote.status === "draft" || quote.status === "sent") && quote.is_expired && (
        <Card title={t("Sign & Accept")}>
          <p>{t("This quote has expired.")}</p>
        </Card>
      )}
      <Dialog title={t("Reject Quote")} open={rejectOpen} onClose={() => setRejectOpen(false)}>
        {rejectOpen && (
          <Form
            fields={[{ name: "reason", label: t("Reason"), type: "textarea", placeholder: t("Tell us why you reject this quote") }]}
            submitLabel={t("Reject Quote")}
            cancelLabel={t("Cancel")}
            onCancel={() => setRejectOpen(false)}
            onSubmit={reject}
            noGuard
          />
        )}
      </Dialog>
      {quote.status === "accepted" && <Badge tone="good">{t("Accepted")}</Badge>}
    </Stack>
  );
}
