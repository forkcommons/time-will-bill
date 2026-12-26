import type { Field } from "../../kit";
import { t } from "../../kit";

export function ItemFormFields(currencies: { value: string; label: string }[]): Field[] {
  return [
    { name: "sku", label: t("SKU"), type: "text", required: true, maxLength: 100 },
    { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
    { name: "description", label: t("Description"), type: "textarea" },
    { name: "category", label: t("Category"), type: "text", placeholder: t("Electronics") },
    { name: "unit", label: t("Unit"), type: "text" },
    { name: "barcode", label: t("Barcode"), type: "text" },
    { name: "currency_code", label: t("Currency"), type: "choice", required: true, options: currencies },
    { name: "default_cost", label: t("Default Cost"), type: "money" },
    { name: "default_price", label: t("Default Price"), type: "money" },
    { name: "reorder_point", label: t("Reorder Point"), type: "number" },
    { name: "reorder_quantity", label: t("Reorder Quantity"), type: "number" },
    { name: "image_url", label: t("Image URL"), type: "text" },
    { name: "notes", label: t("Notes"), type: "textarea" },
    { name: "is_active", label: t("Active"), type: "switch" },
    { name: "is_trackable", label: t("Track Inventory"), type: "switch" },
  ];
}
