// A page of settings from its description (the settings registry of an area).
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "./api.ts";
import { Form, type Field, type Values } from "./form.tsx";
import type { Access } from "./me.ts";
import { useToast } from "./overlay.tsx";
import { t } from "./t.ts";
import { Card, ErrorBox, Loading, PageHead } from "./ui.tsx";

export interface SettingsPageDef extends Access {
  /** The address is /settings/<id>. */
  id: string;
  /** English text, written with msg(). */
  title: string;
  intro?: string;
  /** "you": under "Your settings". "office": in the menu under "Office settings". */
  scope: "you" | "office";
  /** GET gives the values by name, PUT saves them. */
  path: string;
  /** A function, so that the labels are translated when the page is shown. */
  fields: () => Field[];
}

export function SettingsPage({ page }: { page: SettingsPageDef }) {
  const client = useQueryClient();
  const toast = useToast();
  const values = useQuery({ queryKey: ["settings", page.id], queryFn: () => api.get<Values>(page.path) });
  return (
    <>
      <PageHead title={t(page.title)} sub={page.intro && t(page.intro)} />
      <ErrorBox error={values.error} retry={() => void values.refetch()} />
      {values.isPending && <Loading />}
      {values.data && (
        <Card>
          <Form
            fields={page.fields()}
            values={values.data}
            onClearSecret={async (name) => {
              await api.put(page.path, { [name]: null });
              await Promise.all([client.invalidateQueries({ queryKey: ["settings", page.id] }), client.invalidateQueries({ queryKey: ["me"] })]);
              toast(t("Cleared"));
            }}
            onSubmit={async (next) => {
              await api.put(page.path, next);
              await Promise.all([client.invalidateQueries({ queryKey: ["settings", page.id] }), client.invalidateQueries({ queryKey: ["me"] })]);
              toast(t("Saved"));
            }}
          />
        </Card>
      )}
    </>
  );
}
