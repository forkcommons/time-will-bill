# Factur-X / ZUGFeRD (CII) profile names

- Read: 2026-12-26.
- Docs read:
  - `https://fnfe-mpe.org/factur-x/factur-x_en/` (official FNFE-MPE page): profile names MINIMUM,
    BASIC WL, BASIC, EN 16931, EXTENDED; current specification Factur-X 1.10 / ZUGFeRD 2.6,
    published 2026-12-08, applies 2027-01-04, XML syntax CII D25A-1. The page lists no BT-24
    guideline ids.
  - `https://www.invoicexml.com/reference/factur-x-en16931`: BT-24 of the EN 16931 profile is
    `urn:cen.eu:en16931:2017`; `urn:factur-x.eu:1p0:en16931` is the profile name in the
    Factur-X URN scheme, not the value written into BT-24. XMP `fx:ConformanceLevel` is
    `EN 16931`.
  - `https://www.e-rechnungsfreund.de/en/validation-rules/fx-sch-a-000556/`: rule
    FX-SCH-A-000556 ("Specification identifier (BT-24) does not match the EN 16931 profile")
    allows only `urn:cen.eu:en16931:2017` for the EN 16931 profile (Factur-X 1.09.2 / ZUGFeRD
    2.5 rules).

## What we use

- CII `GuidelineSpecifiedDocumentContextParameter/ID` (BT-24) of the EN 16931 profile:
  `urn:cen.eu:en16931:2017`. The old program wrote
  `urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:en16931`, which fails rule
  FX-SCH-A-000556 in the official EN 16931 check.
- The profile name for XMP `fx:ConformanceLevel` is decided from the CII document itself (its
  BT-24), with the names of the Factur-X profiles: MINIMUM, BASIC WL, BASIC, EN 16931, EXTENDED,
  XRECHNUNG. `fx:Version` stays `1.0`, the instance version.
- The embedded file name is `factur-x.xml`.

## Limits and error replies

Not a network service: no limits or error replies. The official check is a Schematron/XSLT
(FACTUR-X_EN16931.sch / .xslt) over the CII XML.

## Doubts

- The FNFE-MPE page names profiles but not BT-24 values; the values above come from the
  InvoiceXML reference and the public rule text of FX-SCH-A-000556.
- Factur-X 1.10 changes the XML syntax base to CII D25A-1 from 2027-01-04; this program still
  writes the EN 16931 CII 100 namespace used by the old program.
- The official check was run again on 2026-12-26 (FIXLIST 132): Factur-X 1.09.2 files from
  `https://raw.githubusercontent.com/akretion/factur-x/master/src/facturx/xsd_and_schematron/facturx-en16931/`
  (Factur-X_EN16931.xsd, FACTUR-X_EN16931.xslt, codedb and the three 1.09 XSDs). Result on
  `cii.xml`: XSD PASS; XSLT with Saxon-HE 12.5: 0 error asserts, one warning
  PEPPOL-EN16931-R008 (empty ApplicableHeaderTradeDelivery, as the old program writes it).
