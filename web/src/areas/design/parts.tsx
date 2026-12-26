// Shared parts of the design screens: page sizes, the PDF preview request, the logo card.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  ApiError,
  Button,
  Card,
  ConfirmDelete,
  Form,
  Row,
  Stack,
  t,
  useToast,
} from "../../kit";
import type { LogoState } from "../settings/types/index.ts";

export const PAGE_SIZES = ["A4", "Letter", "Legal", "A3", "A5", "Tabloid"] as const;
export type PageSize = (typeof PAGE_SIZES)[number];

const MM: Record<PageSize, [number, number]> = {
  A4: [210, 297],
  A5: [148, 210],
  A3: [297, 420],
  Letter: [216, 279],
  Legal: [216, 356],
  Tabloid: [279, 432],
};

/** Page width and height in points (1 pt = 1/72 inch), as the old templates use them. */
export function pagePoints(size: string): { width: number; height: number } {
  const pair = MM[(PAGE_SIZES as readonly string[]).includes(size) ? (size as PageSize) : "A4"];
  return { width: (pair[0] / 25.4) * 72, height: (pair[1] / 25.4) * 72 };
}

export interface DesignMargin {
  top: number;
  right: number;
  bottom: number;
  left: number;
}

export interface DesignPage {
  size: string;
  width?: number;
  height?: number;
  margin?: DesignMargin;
}

export type DesignElement = Record<string, unknown> & {
  type: string;
  x?: number;
  y?: number;
  width?: number;
  height?: number;
};

export interface DesignData {
  page: DesignPage;
  elements: DesignElement[];
  styles?: Record<string, unknown>;
}

export function parseDesign(text: string, size: string): DesignData {
  try {
    const value = JSON.parse(text) as Partial<DesignData>;
    return {
      page: value.page && typeof value.page === "object" ? value.page : { size },
      elements: Array.isArray(value.elements) ? value.elements : [],
      styles: value.styles,
    };
  } catch {
    return { page: { size }, elements: [] };
  }
}

export function numOf(value: unknown, fallback = 0): number {
  const n = typeof value === "number" ? value : typeof value === "string" ? Number(value) : NaN;
  return Number.isFinite(n) ? n : fallback;
}

export function strOf(value: unknown, fallback = ""): string {
  return typeof value === "string" ? value : fallback;
}

export function styleOf(element: DesignElement): Record<string, unknown> {
  const style = element.style;
  return style && typeof style === "object" && !Array.isArray(style) ? (style as Record<string, unknown>) : {};
}

/** Posts a body and gets a PDF back, with the error text of the program when it fails. */
export async function postPdf(path: string, body: unknown): Promise<Blob> {
  let response: Response;
  try {
    response = await fetch(path, {
      method: "POST",
      headers: { "X-TWB": "1", "Content-Type": "application/json", Accept: "application/pdf" },
      credentials: "same-origin",
      body: JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, t("The program could not be reached. Check your connection and try again."));
  }
  const type = response.headers.get("content-type") ?? "";
  if (response.ok && type.includes("pdf")) return response.blob();
  const data = (await response.json().catch(() => null)) as { error?: string; fields?: Record<string, string> } | null;
  throw new ApiError(response.status, data?.error || t("The preview could not be made."), "", data?.fields ?? {});
}

/** The company logo used on bills: show it, upload a new one, remove it. */
export function LogoCard() {
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const q = useQuery({ queryKey: ["settings", "logo"], queryFn: () => api.get<LogoState>("/api/v1/settings/logo") });
  const done = async () => {
    await client.invalidateQueries({ queryKey: ["settings", "logo"] });
  };
  const remove = async () => {
    await api.del("/api/v1/settings/logo");
    await done();
    toast(t("Company logo removed"));
  };
  return (
    <Card title={t("Logo on bills")}>
      <Stack>
        {q.data?.logo_url && (
          <Row>
            <img src={q.data.logo_url} alt={t("Company logo")} style={{ maxHeight: "5rem", maxWidth: "100%" }} />
            <Button variant="danger" small onClick={() => setAsking(true)}>{t("Remove Logo")}</Button>
          </Row>
        )}
        {q.data && !q.data.logo_url && <p className="muted">{t("No logo yet. Upload a picture to show it on bills.")}</p>}
        <Form
          fields={[{ name: "logo", label: t("Upload New Logo"), type: "file", accept: "image/png,image/jpeg,image/gif,image/webp", required: true }]}
          submitLabel={t("Upload Logo")}
          onSubmit={async (values) => {
            const file = values.logo as File | undefined;
            if (!file) return;
            const data = new FormData();
            data.append("logo", file);
            await api.post("/api/v1/settings/logo", data);
            await done();
            toast(t("Company logo uploaded"));
          }}
        />
      </Stack>
      <ConfirmDelete
        open={asking}
        title={t("Remove Logo")}
        lost={t("The logo is removed from bills and the sign-in screen.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Card>
  );
}

/** A PDF in a box, with the browser PDF viewer. */
export function PdfFrame({ url, title, height = "32rem" }: { url: string; title: string; height?: string }) {
  return (
    <iframe
      src={url}
      title={title}
      style={{ width: "100%", height, border: "1px solid var(--line)", borderRadius: "var(--radius)", background: "#fff" }}
    />
  );
}
