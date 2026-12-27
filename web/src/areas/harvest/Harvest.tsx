import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSees,
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  Dialog,
  ErrorBox,
  Form,
  Grid,
  LinkButton,
  Num,
  PageHead,
  Row,
  Stack,
  t,
  type Values,
} from "../../kit";
import { ReportPanel } from "./parts.tsx";
import type { StatusReply } from "./types/index.ts";

const statusApi = "/api/v1/harvest-move-in/status";

export default function HarvestMoveIn() {
  const sees = useSees();
  const client = useQueryClient();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [confirmStartOver, setConfirmStartOver] = useState(false);

  const statusQuery = useQuery({
    queryKey: ["harvest", "status"],
    queryFn: () => api.get<StatusReply>(statusApi),
    refetchInterval: (query) => (query.state.data?.status === "running" ? 1000 : false),
  });
  const status = statusQuery.data;
  const running = status?.status === "running";
  const stopped = status?.status === "stopped";
  const failed = status?.status === "failed";
  const loadUnknown = Boolean(status?.load_unknown);
  const loaded = Boolean(status?.load_ok);

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["harvest", "status"] });
  };

  const act = async (path: string, label: string) => {
    setBusy(label);
    setError(null);
    try {
      await api.post(`/api/v1/harvest-move-in/${path}`, {});
      await refresh();
    } catch (problem) {
      setError(problem);
    } finally {
      setBusy(null);
    }
  };

  const copyFields = [
    { name: "account_id", label: t("Account ID"), type: "text" as const, required: true, autoComplete: "off" },
    { name: "token", label: t("Token"), type: "password" as const, required: true, autoComplete: "off" },
  ];

  const copyData = async (values: Values) => {
    await api.post("/api/v1/harvest-move-in/fetch", {
      account_id: String(values.account_id ?? ""),
      token: String(values.token ?? ""),
    });
    await refresh();
  };

  const canRetryFetch = Boolean(status && (stopped || (failed && status.step === "fetch")));
  const canStartOver = Boolean(
    status &&
      !status.load_ok &&
      !status.load_unknown &&
      (stopped || failed || (status.export_id !== null && status.copy_ready && !status.check_ok)),
  );
  const actionOff = running || busy !== null;

  return (
    <Stack gap="large">
      <PageHead title={t("Move in from Harvest")} sub={t("Copy your Harvest data, check it, then bring it in.")} />
      <ErrorBox error={error} />

      {status && running && (
        <Card>
          <Row><Badge tone="info">{t("Working...")}</Badge><span><Data>{status.message || t("Working...")}</Data></span></Row>
        </Card>
      )}
      {status && !running && loadUnknown && (
        <Card>
          <p><strong>{t("We do not know if the data was saved. Click Check to see.")}</strong></p>
        </Card>
      )}
      {status && !running && !loadUnknown && stopped && (
        <Card>
          <Stack>
            <p><strong>{t("The job stopped before it finished.")}</strong></p>
            <p>{t("Try again or start over.")}</p>
            {canStartOver && (
              <div>
                <Button disabled={actionOff} onClick={() => setConfirmStartOver(true)}>
                  {t("Start over")}
                </Button>
              </div>
            )}
          </Stack>
        </Card>
      )}
      {status && !running && !loadUnknown && !stopped && failed && (
        <Card>
          <Stack>
            <p><strong><Data>{status.message || t("Could not finish. Try again.")}</Data></strong></p>
            {canStartOver && (
              <div>
                <Button disabled={actionOff} onClick={() => setConfirmStartOver(true)}>
                  {t("Start over")}
                </Button>
              </div>
            )}
          </Stack>
        </Card>
      )}

      {status?.missing_files && (
        <Card>
          <Stack>
            <p><strong>{t("Some files could not be downloaded.")}</strong></p>
            {status.missing_files.invoice_pdfs.count > 0 && (
              <p>{t("Bill PDFs missing")}: <Num value={status.missing_files.invoice_pdfs.count} /></p>
            )}
            {status.missing_files.receipts.count > 0 && (
              <p>{t("Receipts missing")}: <Num value={status.missing_files.receipts.count} /></p>
            )}
            {[...status.missing_files.invoice_pdfs.names, ...status.missing_files.receipts.names].length > 0 && (
              <p>
                {t("Missing files")}:{" "}
                {[...status.missing_files.invoice_pdfs.names, ...status.missing_files.receipts.names].map((name, index) => (
                  <span key={`${name}-${index}`}><Data>{name}</Data>{index < status.missing_files!.invoice_pdfs.names.length + status.missing_files!.receipts.names.length - 1 ? ", " : ""}</span>
                ))}
              </p>
            )}
            <Row>
              <Button
                disabled={!status.can_retry_files || actionOff}
                onClick={() => void act("retry-files", t("Trying again..."))}
              >
                {t("Try the missing files again")}
              </Button>
              <span role="status">{busy === t("Trying again...") ? t("Trying again...") : ""}</span>
            </Row>
          </Stack>
        </Card>
      )}

      <Card title={t("Copy")} actions={<Badge tone="info">{t("Step {number}", { number: 1 })}</Badge>}>
        <Stack>
          <p>{t("In Harvest, open your ID page, then Developers > Personal access token. Copying only reads your data and changes nothing in Harvest.")}</p>
          {loaded ? (
            <p>{t("Your Harvest data is already in. The old bill PDFs are kept here.")}</p>
          ) : !running ? (
            <Form
              fields={copyFields}
              values={{ account_id: "", token: "" }}
              submitLabel={t("Copy my data")}
              onSubmit={copyData}
            />
          ) : null}
          {status?.step === "fetch" && status.status === "ok" && status.message && (
            <p><Badge tone="good"><Data>{status.message}</Data></Badge></p>
          )}
          {canRetryFetch && (
            <p>{t("An earlier copy did not finish. Copying again uses a new folder.")}</p>
          )}
        </Stack>
      </Card>

      <Card title={t("Check")} actions={<Badge tone="info">{t("Step {number}", { number: 2 })}</Badge>}>
        <Stack>
          <p>{t("Compare the copied data with what is here. Nothing is saved yet.")}</p>
          <Row>
            <Button
              disabled={!status?.can_check || actionOff} title={status?.can_check ? undefined : t("Copy the data from Harvest first")}
              onClick={() => void act("check", t("Checking..."))}
            >
              {t("Check")}
            </Button>
            <span role="status">{busy === t("Checking...") ? t("Checking...") : ""}</span>
          </Row>
          {status?.step === "check" && status.status === "ok" && status.message && (
            <p><Badge tone="good"><Data>{status.message}</Data></Badge></p>
          )}
          {status?.check_report && !loaded && <ReportPanel view={status.check_report} saved={false} />}
        </Stack>
      </Card>

      <Card title={t("Bring it in")} actions={<Badge tone="info">{t("Step {number}", { number: 3 })}</Badge>}>
        <Stack>
          <p>{t("This changes your app data. Do it when nobody else is working in the app.")}</p>
          <p>{t("Make a backup first.")} <LinkButton to="/backups" small>{t("Open Backups")}</LinkButton></p>
          <Row>
            <Button
              variant="primary"
              disabled={!status?.can_load || actionOff} title={status?.can_load ? undefined : t("Check the copied data first")}
              onClick={() => setConfirmOpen(true)}
            >
              {t("Bring it in")}
            </Button>
            <span role="status">{busy === t("Bringing it in...") ? t("Bringing it in...") : ""}</span>
          </Row>
        </Stack>
      </Card>

      <Card title={t("Done")} actions={<Badge tone="info">{t("Step {number}", { number: 4 })}</Badge>}>
        <Stack>
          {loaded ? (
            <>
              <p>{t("Your Harvest data is in.")}</p>
              {status?.done_report && <ReportPanel view={status.done_report} saved />}
              {status?.export_id && (
                <Grid min={16}>
                  {sees.prices && <a className="btn" href="/api/v1/harvest-move-in/bill-pdfs.zip" download>
                    {t("Download old bill PDFs (ZIP)")}
                  </a>}
                  <span className="muted">{t("The old bill PDFs are in one ZIP file.")}</span>
                </Grid>
              )}
            </>
          ) : (
            <p>{t("The result will show here after the load.")}</p>
          )}
        </Stack>
      </Card>

      <ConfirmDelete
        open={confirmStartOver}
        title={t("Start over?")}
        lost={t("The copied Harvest data, bill PDFs and receipts on this computer are deleted. Nothing in Harvest changes.")}
        label={t("Start over")}
        onClose={() => setConfirmStartOver(false)}
        onDelete={async () => {
          setConfirmStartOver(false);
          await act("start-over", t("Starting over..."));
        }}
      />
      <Dialog
        open={confirmOpen}
        title={t("Bring it in?")}
        onClose={() => setConfirmOpen(false)}
        actions={
          <>
            <Button onClick={() => setConfirmOpen(false)}>{t("Cancel")}</Button>
            <Button
              variant="danger"
              disabled={actionOff}
              onClick={() => {
                setConfirmOpen(false);
                void act("load", t("Bringing it in..."));
              }}
            >
              {t("Bring it in")}
            </Button>
          </>
        }
      >
        <p>{t("Bring in the Harvest data now? Make a backup first, and make sure nobody else is working in the app.")}</p>
      </Dialog>
    </Stack>
  );
}
