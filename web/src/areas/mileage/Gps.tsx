import { useState } from "react";
import { api, Button, Card, Facts, Form, Num, PageHead, Row, Stack, t, type Values } from "../../kit";
import { projectField } from "./fields.ts";
import { mileageApi } from "./parts.tsx";
import type { ExpenseRef, MileageTrack } from "./types/index.ts";

const startFields = () => [
  projectField(mileageApi),
  {
    name: "rate_per_km",
    label: t("Rate per km"),
    type: "number" as const,
    placeholder: "0.50",
  },
];

function here(): Promise<{ latitude: number; longitude: number }> {
  return new Promise((resolve, reject) => {
    if (!navigator.geolocation) {
      reject(new Error(t("Geolocation is not supported by this browser.")));
      return;
    }
    navigator.geolocation.getCurrentPosition(
      (pos) => resolve({ latitude: pos.coords.latitude, longitude: pos.coords.longitude }),
      () => reject(new Error(t("The location could not be read."))),
      { enableHighAccuracy: true, timeout: 15000, maximumAge: 0 },
    );
  });
}

export default function Gps() {
  const [setup, setSetup] = useState<Values>({});
  const [trackId, setTrackId] = useState<number | null>(null);
  const [active, setActive] = useState(false);
  const [distanceKm, setDistanceKm] = useState<number | null>(null);
  const [distanceMiles, setDistanceMiles] = useState<number | null>(null);
  const [made, setMade] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");

  const start = async () => {
    setError("");
    setMessage("");
    try {
      const loc = await here();
      const reply = await api.post<{ track_id: number; track: MileageTrack }>(
        `${mileageApi}/gps/start`,
        loc,
      );
      setTrackId(reply.track_id);
      setActive(true);
      setDistanceKm(null);
      setDistanceMiles(null);
      setMade(false);
      setMessage(t("GPS tracking started"));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("Something went wrong. Please try again."));
    }
  };

  const addPoint = async () => {
    if (trackId === null) return;
    setError("");
    try {
      const loc = await here();
      await api.post(`${mileageApi}/gps/${trackId}/point`, loc);
      setMessage(t("Track point added"));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("Something went wrong. Please try again."));
    }
  };

  const stop = async () => {
    if (trackId === null) return;
    setError("");
    try {
      const loc = await here();
      const reply = await api.post<{ distance_km: number | null; distance_miles: number | null }>(
        `${mileageApi}/gps/${trackId}/stop`,
        loc,
      );
      setDistanceKm(reply.distance_km);
      setDistanceMiles(reply.distance_miles);
      setActive(false);
      setMessage(t("GPS tracking stopped"));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("Something went wrong. Please try again."));
    }
  };

  const makeExpense = async () => {
    if (trackId === null) return;
    setError("");
    try {
      const project = setup.project_id as { value: number | string } | null | undefined;
      const rate = typeof setup.rate_per_km === "string" ? setup.rate_per_km : "";
      const reply = await api.post<{ expense: ExpenseRef }>(`${mileageApi}/gps/${trackId}/expense`, {
        project_id: project?.value ?? null,
        rate_per_km: rate.trim() === "" ? null : rate,
      });
      setMade(true);
      setMessage(t("Expense created: #{id}", { id: reply.expense.id }));
    } catch (e) {
      setError(e instanceof Error ? e.message : t("Something went wrong. Please try again."));
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("GPS Mileage Tracking")}
        sub={t("Use your device GPS to record route points, calculate distance, and convert the track into an expense.")}
        back={{ to: "/mileage", label: t("Mileage") }}
      />
      <Card>
        <Stack>
          {!active && (
            <Form
              fields={startFields()}
              submitLabel={t("Start")}
              noGuard
              onChange={setSetup}
              onSubmit={start}
            />
          )}
          <Row>
            <Button onClick={() => void addPoint()} disabled={!active} title={active ? undefined : t("Start a track first")}>{t("Add Point")}</Button>
            <Button onClick={() => void stop()} disabled={!active} title={active ? undefined : t("Start a track first")}>{t("Stop")}</Button>
            <Button onClick={() => void makeExpense()} disabled={active || trackId === null || made} title={made ? t("The expense is made") : t("Record and stop a track first")}>
              {t("Create Expense from Track")}
            </Button>
          </Row>
          {message && <p role="status">{message}</p>}
          {error && <p className="field-error" role="alert">{error}</p>}
          <Facts
            items={[
              [t("Track ID"), trackId === null ? <span className="muted">—</span> : <Num value={trackId} />],
              [t("Status"), active ? t("Tracking") : t("Idle")],
              [
                t("Distance (km)"),
                distanceKm === null ? <span className="muted">—</span> : <Num value={distanceKm} decimals={2} />,
              ],
              [
                t("Distance (miles)"),
                distanceMiles === null ? <span className="muted">—</span> : <Num value={distanceMiles} decimals={2} />,
              ],
            ]}
          />
        </Stack>
      </Card>
    </Stack>
  );
}
