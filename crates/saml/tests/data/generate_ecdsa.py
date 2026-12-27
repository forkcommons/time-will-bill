"""Make the ECDSA-signed SAML test data for crates/saml tests.

Independent signer: cryptography + lxml, using a P-256 key and a
self-signed certificate. Fixed clock: 2026-01-15T12:00:00Z, like generate.py.

All names are example.test placeholders. No real names, addresses or keys.
"""

from __future__ import annotations

import base64
import datetime as dt
import hashlib
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.x509.oid import NameOID
from lxml import etree

HERE = Path(__file__).resolve().parent

IDP_ENTITY = "https://idp.example.test/metadata"
SP_ENTITY = "https://sp.example.test/auth/saml/metadata"
SP_ACS = "https://sp.example.test/auth/saml/acs"
NS_PROTOCOL = "urn:oasis:names:tc:SAML:2.0:protocol"
NS_ASSERTION = "urn:oasis:names:tc:SAML:2.0:assertion"
NS_DSIG = "http://www.w3.org/2000/09/xmldsig#"
NAMEID_EMAIL = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress"
STATUS_SUCCESS = "urn:oasis:names:tc:SAML:2.0:status:Success"
ECDSA_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256"
EXC_C14N = "http://www.w3.org/2001/10/xml-exc-c14n#"


def write(name: str, text: str) -> None:
    (HERE / name).write_text(text, encoding="utf-8")


def assertion_xml(assertion_id: str) -> str:
    return (
        f'<saml:Assertion xmlns:saml="{NS_ASSERTION}" ID="{assertion_id}" Version="2.0" IssueInstant="2026-01-15T11:59:30Z">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        "<saml:Subject>"
        f'<saml:NameID Format="{NAMEID_EMAIL}">alice@example.test</saml:NameID>'
        '<saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer">'
        f'<saml:SubjectConfirmationData NotOnOrAfter="2026-01-15T12:04:00Z" Recipient="{SP_ACS}" InResponseTo="_req-ecdsa-1"/>'
        "</saml:SubjectConfirmation>"
        "</saml:Subject>"
        '<saml:Conditions NotBefore="2026-01-15T11:59:00Z" NotOnOrAfter="2026-01-15T12:04:00Z">'
        f"<saml:AudienceRestriction><saml:Audience>{SP_ENTITY}</saml:Audience></saml:AudienceRestriction>"
        "</saml:Conditions>"
        '<saml:AuthnStatement AuthnInstant="2026-01-15T11:59:30Z" SessionIndex="_sess-ecdsa-1" SessionNotOnOrAfter="2026-01-15T20:00:00Z">'
        "<saml:AuthnContext><saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport</saml:AuthnContextClassRef></saml:AuthnContext>"
        "</saml:AuthnStatement>"
        "<saml:AttributeStatement>"
        '<saml:Attribute Name="mail"><saml:AttributeValue>alice@example.test</saml:AttributeValue></saml:Attribute>'
        "</saml:AttributeStatement>"
        "</saml:Assertion>"
    )


def response_xml(assertion: str) -> str:
    return (
        f'<samlp:Response xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" ID="_resp-ecdsa-1" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" Destination="{SP_ACS}" InResponseTo="_req-ecdsa-1">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        f'<samlp:Status><samlp:StatusCode Value="{STATUS_SUCCESS}"/></samlp:Status>'
        f"{assertion}"
        "</samlp:Response>"
    )


def sign_ecdsa_response(key: ec.EllipticCurvePrivateKey, cert_pem: bytes, *, wrong: bool = False) -> str:
    assertion_id = "_assert-ecdsa-1"
    root = etree.fromstring(response_xml(assertion_xml(assertion_id)).encode())
    assertion = root.find(f".//{{{NS_ASSERTION}}}Assertion")
    assertion_c14n = etree.tostring(assertion, method="c14n", exclusive=True)
    digest = base64.b64encode(hashlib.sha256(assertion_c14n).digest()).decode()
    signed_info_xml = (
        f'<ds:SignedInfo xmlns:ds="{NS_DSIG}">'
        f'<ds:CanonicalizationMethod Algorithm="{EXC_C14N}"/>'
        f'<ds:SignatureMethod Algorithm="{ECDSA_SHA256}"/>'
        f'<ds:Reference URI="#{assertion_id}">'
        '<ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2000/09/xmldsig#enveloped-signature"/>'
        '<ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms>'
        '<ds:DigestMethod Algorithm="http://www.w3.org/2001/04/xmlenc#sha256"/>'
        f"<ds:DigestValue>{digest}</ds:DigestValue></ds:Reference></ds:SignedInfo>"
    )
    signed_info_c14n = etree.tostring(
        etree.fromstring(signed_info_xml.encode()),
        method="c14n",
        exclusive=True,
    )
    signature = key.sign(signed_info_c14n, ec.ECDSA(hashes.SHA256()))
    if wrong:
        raw = bytearray(signature)
        raw[-1] ^= 0x55
        signature = bytes(raw)
    cert_der = x509.load_pem_x509_certificate(cert_pem).public_bytes(
        serialization.Encoding.DER
    )
    cert_b64 = base64.b64encode(cert_der).decode()
    signature_xml = (
        f'<ds:Signature xmlns:ds="{NS_DSIG}">{signed_info_xml}'
        f"<ds:SignatureValue>{base64.b64encode(signature).decode()}</ds:SignatureValue>"
        "<ds:KeyInfo><ds:X509Data>"
        f"<ds:X509Certificate>{cert_b64}</ds:X509Certificate>"
        "</ds:X509Data></ds:KeyInfo></ds:Signature>"
    )
    assertion.insert(1, etree.fromstring(signature_xml.encode()))
    return etree.tostring(root, xml_declaration=False, encoding="UTF-8").decode()


def main() -> None:
    key = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "idp-ecdsa-example")])
    cert = (
        x509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(x509.random_serial_number())
        .not_valid_before(dt.datetime(2020, 1, 1, tzinfo=dt.timezone.utc))
        .not_valid_after(dt.datetime(2040, 1, 1, tzinfo=dt.timezone.utc))
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .sign(key, hashes.SHA256())
    )
    key_pem = key.private_bytes(
        serialization.Encoding.PEM,
        serialization.PrivateFormat.PKCS8,
        serialization.NoEncryption(),
    )
    cert_pem = cert.public_bytes(serialization.Encoding.PEM)
    write("idp_ecdsa_key.pem", key_pem.decode())
    write("idp_ecdsa_cert.pem", cert_pem.decode())
    write("response_ecdsa.xml", sign_ecdsa_response(key, cert_pem))
    write("response_ecdsa_wrong.xml", sign_ecdsa_response(key, cert_pem, wrong=True))
    print("ECDSA test data written to", HERE)


if __name__ == "__main__":
    main()
