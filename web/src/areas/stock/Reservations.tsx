import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Button, Card, ConfirmDelete, DateText, Dialog, LinkButton, Loading, Num, PageHead, Row, Stack, Tabs, t, useCan, useToast, type Page } from "../../kit";
import { Name, ReservationBadge, StockNav, reservationsApi } from "./parts.tsx";
import type { Reservation } from "./types/index.ts";

const STATUSES = ["reserved", "fulfilled", "cancelled", "expired", "all"] as const;

export default function ReservationsPage() {
  const can = useCan();
  const client = useQueryClient();
  const toast = useToast();
  const [status, setStatus] = useState("reserved");
  const [page, setPage] = useState(1);
  const [asking, setAsking] = useState<{ id: number; action: "fulfill" | "cancel" } | null>(null);
  const query = useQuery({
    queryKey: ["stock", "reservations", status, page],
    queryFn: () => api.get<Page<Reservation>>(reservationsApi, { status, page, per_page: 25 }),
  });
  const refresh = () => client.invalidateQueries({ queryKey: ["stock"] });
  const act = async (id: number, action: "fulfill" | "cancel") => {
    const reply = await api.post<{ message: string }>(`${reservationsApi}/${id}/${action}`, {});
    await refresh();
    toast(t(reply.message));
  };
  const data = query.data;
  const total = data?.total ?? 0;
  const pages = Math.max(1, Math.ceil(total / (data?.per_page ?? 25)));

  return (
    <Stack gap="large">
      <PageHead title={t("Stock Reservations")} sub={t("Manage reserved stock for quotes and invoices")} back={{ to: "/inventory", label: t("Stock Items") }} />
      <StockNav />
      <Card>
        <Tabs
          label={t("Status")}
          value={status}
          onChange={(next) => {
            setStatus(next);
            setPage(1);
          }}
          tabs={STATUSES.map((s) => ({
            id: s,
            label: s === "all" ? t("All") : s === "reserved" ? t("Reserved") : s === "fulfilled" ? t("Fulfilled") : s === "cancelled" ? t("Cancelled") : t("Expired"),
          }))}
        />
        {query.isPending && <Loading />}
        {data && data.items.length === 0 && (
          <div className="empty">
            <h3>{t("No Reservations Yet")}</h3>
            <p>{t("Reserve stock for projects or orders before fulfillment.")}</p>
            <Row>
              <LinkButton to="/inventory" variant="primary">{t("Browse Stock Items")}</LinkButton>
            </Row>
          </div>
        )}
        {data && data.items.length > 0 && (
          <>
            <div className="table-wrap">
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Item")}</th>
                    <th scope="col">{t("Warehouse")}</th>
                    <th scope="col" className="end">{t("Quantity")}</th>
                    <th scope="col">{t("Type")}</th>
                    <th scope="col">{t("Reference")}</th>
                    <th scope="col">{t("Status")}</th>
                    <th scope="col">{t("Reserved At")}</th>
                    <th scope="col">{t("Expires At")}</th>
                    <th scope="col">{t("Actions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.items.map((r) => (
                    <tr key={r.id}>
                      <td data-label={t("Item")}>
                        <Link to={`/inventory/items/${r.stock_item_id}`}>
                          <Name>{`${r.stock_item_name ?? ""} (${r.stock_item_sku ?? ""})`}</Name>
                        </Link>
                      </td>
                      <td data-label={t("Warehouse")}>
                        <Link to={`/inventory/warehouses/${r.warehouse_id}`}><Name>{r.warehouse_code}</Name></Link>
                      </td>
                      <td data-label={t("Quantity")} className="end"><Num value={r.quantity} /></td>
                      <td data-label={t("Type")}><Name>{r.reservation_type}</Name></td>
                      <td data-label={t("Reference")}><Name>{`${r.reservation_type} #${r.reservation_id}`}</Name></td>
                      <td data-label={t("Status")}><ReservationBadge status={r.status} /></td>
                      <td data-label={t("Reserved At")}><DateText value={r.reserved_at} /></td>
                      <td data-label={t("Expires At")}><DateText value={r.expires_at} /></td>
                      <td data-label={t("Actions")}>
                        {r.status === "reserved" && can("manage_stock_reservations") && (
                          <Row>
                            <Button small onClick={() => setAsking({ id: r.id, action: "fulfill" })}>{t("Fulfill")}</Button>
                            <Button small variant="danger" onClick={() => setAsking({ id: r.id, action: "cancel" })}>{t("Cancel")}</Button>
                          </Row>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {total > 0 && (
              <nav className="row between pager" aria-label={t("Pages")}>
                <span className="muted">{t("{count} entries", { count: total })}</span>
                <span className="row">
                  <Button small disabled={page <= 1} onClick={() => setPage(page - 1)}>{t("Previous")}</Button>
                  <span>{t("Page {page} of {pages}", { page, pages })}</span>
                  <Button small disabled={page >= pages} onClick={() => setPage(page + 1)}>{t("Next")}</Button>
                </span>
              </nav>
            )}
          </>
        )}
      </Card>
      <Dialog
        title={t("Fulfill Reservation")}
        open={asking?.action === "fulfill"}
        onClose={() => setAsking(null)}
        actions={
          <>
            <Button onClick={() => setAsking(null)}>{t("Cancel")}</Button>
            <Button
              variant="primary"
              onClick={async () => {
                if (!asking) return;
                const id = asking.id;
                setAsking(null);
                await act(id, "fulfill");
              }}
            >
              {t("Fulfill")}
            </Button>
          </>
        }
      >
        <p>{t("The reservation is fulfilled and the reserved stock leaves the warehouse.")}</p>
      </Dialog>
      <ConfirmDelete
        open={asking?.action === "cancel"}
        title={t("Cancel Reservation")}
        lost={t("The reservation is cancelled and its stock is free again.")}
        label={t("Cancel Reservation")}
        onClose={() => setAsking(null)}
        onDelete={async () => {
          if (!asking) return;
          await act(asking.id, "cancel");
          setAsking(null);
        }}
      />
    </Stack>
  );
}
