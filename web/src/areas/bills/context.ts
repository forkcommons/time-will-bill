/** What `/api/v1/invoices/form-context` answers. */
export interface FormContext {
  projects: { id: number; name: string }[];
  seller: {
    billing_enabled: boolean;
    billing_entities: { id: number; short_name: string }[];
    billing_entity_data: Record<string, { accounts: { id: number; currency: string; label: string }[] }>;
  };
  bill_to: {
    client_entities_enabled: boolean;
    client_entity_data: { byClient: Record<string, { id: number; legal_name: string; active: boolean }[]> } | null;
  };
}
