import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { api, Button, Dialog, Form, t, useToast } from "../../kit";

/** A new client made from the project form, through the clients door. */
export function NewClient({ onMade }: { onMade: (client: { id: number; name: string }) => void }) {
  const [open, setOpen] = useState(false);
  const client = useQueryClient();
  const toast = useToast();
  return (
    <>
      <Button small onClick={() => setOpen(true)}>{t("Create new client")}</Button>
      <Dialog title={t("Create Client")} open={open} onClose={() => setOpen(false)}>
        {open && (
          <Form
            fields={[
              { name: "name", label: t("Client Name"), type: "text", required: true },
              { name: "default_hourly_rate", label: t("Default Hourly Rate"), type: "money" },
              { name: "description", label: t("Description"), type: "textarea" },
              { name: "contact_person", label: t("Contact Person"), type: "text" },
              { name: "email", label: t("Email"), type: "text" },
            ]}
            submitLabel={t("Create Client")}
            onCancel={() => setOpen(false)}
            noGuard
            onSubmit={async (values) => {
              const reply = await api.post<{ client: { id: number; name: string } }>("/api/v1/clients", values);
              await client.invalidateQueries({ queryKey: ["projects", "clients"] });
              await client.invalidateQueries({ queryKey: ["clients"] });
              toast(t("Client created successfully"));
              setOpen(false);
              onMade(reply.client);
            }}
          />
        )}
      </Dialog>
    </>
  );
}
