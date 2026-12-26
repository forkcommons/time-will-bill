import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, DateText, Dialog, ErrorBox, Form, Loading, Num, PageHead, Stack, t, useToast, type Field, type Values } from "../../kit";
import { codes } from "./parts.tsx";
import type { Currencies, Currency, ExchangeRate } from "./types/index.ts";

export default function CurrenciesPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [currency, setCurrency] = useState<Currency | "new" | null>(null);
  const [rate, setRate] = useState<ExchangeRate | "new" | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [fetching, setFetching] = useState(false);
  const list = useQuery({ queryKey: ["prices-currencies"], queryFn: () => api.get<Currencies>("/api/v1/currencies") });
  const rates = useQuery({ queryKey: ["prices-rates"], queryFn: () => api.get<{ exchange_rates: ExchangeRate[] }>("/api/v1/exchange-rates") });

  const currencyFields = (isNew: boolean): Field[] => [
    ...(isNew ? [{ name: "code", label: t("Code"), type: "text", required: true, maxLength: 3 } as Field] : []),
    { name: "name", label: t("Name"), type: "text", required: true },
    { name: "symbol", label: t("Symbol"), type: "text", maxLength: 8 },
    { name: "decimal_places", label: t("Decimal places"), type: "number", required: true },
    { name: "is_active", label: t("Offered in forms"), type: "switch" },
  ];
  const rateFields = (isNew: boolean): Field[] => {
    const known = codes((list.data?.currencies ?? []).map((c) => c.code));
    return [
      ...(isNew
        ? [
            { name: "base_code", label: t("From currency"), type: "choice", required: true, options: known } as Field,
            { name: "quote_code", label: t("To currency"), type: "choice", required: true, options: known } as Field,
          ]
        : []),
      { name: "rate", label: t("Rate"), type: "text", required: true, help: t("How much of the second currency one unit of the first buys") },
      { name: "date", label: t("Date"), type: "date", required: true },
      { name: "source", label: t("Source"), type: "text" },
    ];
  };
  const saveCurrency = async (values: Values) => {
    const body = { ...values, decimal_places: Number(values.decimal_places) };
    if (currency === "new") await api.post("/api/v1/currencies", body);
    else await api.put(`/api/v1/currencies/${currency!.code}`, body);
    setCurrency(null);
    await client.invalidateQueries({ queryKey: ["prices-currencies"] });
    toast(t("Currency saved"));
  };
  const saveRate = async (values: Values) => {
    const body = { ...values, rate: String(values.rate).replace(",", ".") };
    if (rate === "new") await api.post("/api/v1/exchange-rates", body);
    else await api.put(`/api/v1/exchange-rates/${rate!.id}`, body);
    setRate(null);
    await client.invalidateQueries({ queryKey: ["prices-rates"] });
    toast(t("Exchange rate saved"));
  };
  const fetchRates = async () => {
    setError(null);
    setFetching(true);
    try {
      const done = await api.post<{ updated: number }>("/api/v1/exchange-rates/fetch", {});
      await client.invalidateQueries({ queryKey: ["prices-rates"] });
      toast(t("{count} rates saved", { count: done.updated }));
    } catch (e) {
      setError(e);
    } finally {
      setFetching(false);
    }
  };

  return (
    <Stack gap="large">
      <PageHead title={t("Currencies")} sub={t("Currencies and exchange rates")} back={{ to: "/prices", label: t("Prices and costs") }} />
      <ErrorBox error={list.error ?? rates.error ?? error} />
      {!list.data || !rates.data ? <Loading /> : (
        <>
          <Card title={t("Currencies")} actions={<Button variant="primary" onClick={() => setCurrency("new")}>{t("Add currency")}</Button>}>
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr><th>{t("Code")}</th><th>{t("Name")}</th><th>{t("Symbol")}</th><th className="end">{t("Decimal places")}</th><th>{t("Status")}</th><th className="end">{t("Actions")}</th></tr>
                </thead>
                <tbody>
                  {list.data.currencies.map((c) => (
                    <tr key={c.code}>
                      <td data-raw="" data-label={t("Code")}>{c.code}</td>
                      <td data-raw="" data-label={t("Name")}>{c.name}</td>
                      <td data-raw="" data-label={t("Symbol")}>{c.symbol}</td>
                      <td className="end" data-label={t("Decimal places")}><Num value={c.decimal_places} /></td>
                      <td data-label={t("Status")}>{c.is_active ? <Badge tone="good">{t("Active")}</Badge> : <Badge>{t("Inactive")}</Badge>}</td>
                      <td className="end" data-label={t("Actions")}><Button small onClick={() => setCurrency(c)}>{t("Edit")}</Button></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </Card>
          <Card
            title={t("Exchange rates")}
            actions={<><Button disabled={fetching} onClick={() => void fetchRates()}>{t("Get today's rates")}</Button><Button variant="primary" onClick={() => setRate("new")}>{t("Add rate")}</Button></>}
          >
            {!rates.data.exchange_rates.length ? <p className="muted">{t("No exchange rates yet.")}</p> : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr><th>{t("Date")}</th><th>{t("From")}</th><th>{t("To")}</th><th className="end">{t("Rate")}</th><th>{t("Source")}</th><th className="end">{t("Actions")}</th></tr>
                  </thead>
                  <tbody>
                    {rates.data.exchange_rates.map((r) => (
                      <tr key={r.id}>
                        <td data-label={t("Date")}><DateText value={r.date} /></td>
                        <td data-raw="" data-label={t("From")}>{r.base_code}</td>
                        <td data-raw="" data-label={t("To")}>{r.quote_code}</td>
                        <td className="end" data-fmt="" data-label={t("Rate")}>{r.rate}</td>
                        <td data-raw="" data-label={t("Source")}>{r.source}</td>
                        <td className="end" data-label={t("Actions")}><Button small onClick={() => setRate(r)}>{t("Edit")}</Button></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </>
      )}
      <Dialog title={currency === "new" ? t("Add currency") : t("Change currency")} open={currency !== null} onClose={() => setCurrency(null)}>
        {currency !== null && (
          <Form noGuard fields={currencyFields(currency === "new")} values={currency === "new" ? { decimal_places: 2, is_active: true } : { ...currency }} onCancel={() => setCurrency(null)} onSubmit={saveCurrency} />
        )}
      </Dialog>
      <Dialog title={rate === "new" ? t("Add rate") : t("Change rate")} open={rate !== null} onClose={() => setRate(null)}>
        {rate !== null && (
          <Form noGuard fields={rateFields(rate === "new")} values={rate === "new" ? {} : { ...rate }} onCancel={() => setRate(null)} onSubmit={saveRate} />
        )}
      </Dialog>
    </Stack>
  );
}
