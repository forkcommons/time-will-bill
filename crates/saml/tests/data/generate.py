"""Make the keys and signed SAML test data for crates/saml tests.

This is an INDEPENDENT signer: Python signxml 5.6.1 + cryptography 51 +
lxml 6.2, run once in a temporary venv. The crate's Rust code does not run
this script; it only reads the files this script writes.

Fixed clock for every time value: 2026-01-15T12:00:00Z (the tests use the
same instant as "now").

All names are example.test placeholders. No real names, addresses or keys.
"""

from __future__ import annotations

import base64
import datetime as dt
import hashlib
import os
import urllib.parse
import zlib
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import padding as asym_padding
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.x509.oid import NameOID
from lxml import etree
from signxml import XMLSigner

HERE = Path(__file__).resolve().parent

IDP_ENTITY = "https://idp.example.test/metadata"
SP_ENTITY = "https://sp.example.test/auth/saml/metadata"
SP_ACS = "https://sp.example.test/auth/saml/acs"
SP_SLO = "https://sp.example.test/auth/saml/slo"
IDP_SSO = "https://idp.example.test/sso"
IDP_SLO = "https://idp.example.test/slo"

NS_PROTOCOL = "urn:oasis:names:tc:SAML:2.0:protocol"
NS_ASSERTION = "urn:oasis:names:tc:SAML:2.0:assertion"
NS_DSIG = "http://www.w3.org/2000/09/xmldsig#"
NS_XENC = "http://www.w3.org/2001/04/xmlenc#"
NAMEID_EMAIL = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress"
BINDING_REDIRECT = "urn:oasis:names:tc:SAML:2.0:bindings:HTTP-Redirect"
STATUS_SUCCESS = "urn:oasis:names:tc:SAML:2.0:status:Success"
RSA_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"
EXC_C14N = "http://www.w3.org/2001/10/xml-exc-c14n#"


def write(name: str, text: str) -> None:
    (HERE / name).write_text(text, encoding="utf-8")


def make_key_and_cert(cn: str, prefix: str) -> tuple[rsa.RSAPrivateKey, bytes]:
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, cn)])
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
    write(f"{prefix}_key.pem", key_pem.decode())
    write(f"{prefix}_cert.pem", cert_pem.decode())
    return key, cert_pem


def signer(
    signature_algorithm: str = "rsa-sha256", digest_algorithm: str = "sha256"
) -> XMLSigner:
    return XMLSigner(
        signature_algorithm=signature_algorithm,
        digest_algorithm=digest_algorithm,
        c14n_algorithm=EXC_C14N,
    )


def signed_element(
    element: etree._Element,
    key: rsa.RSAPrivateKey,
    cert_pem: bytes,
    reference_uri: str,
    signature_algorithm: str = "rsa-sha256",
    digest_algorithm: str = "sha256",
) -> etree._Element:
    return signer(signature_algorithm, digest_algorithm).sign(
        element,
        key=key,
        cert=cert_pem,
        reference_uri=reference_uri,
    )


def sign_subtree(
    root: etree._Element,
    element: etree._Element,
    key: rsa.RSAPrivateKey,
    cert_pem: bytes,
    reference_uri: str,
    signature_algorithm: str = "rsa-sha256",
    digest_algorithm: str = "sha256",
) -> None:
    signed = signed_element(
        element, key, cert_pem, reference_uri, signature_algorithm, digest_algorithm
    )
    parent = element.getparent()
    index = parent.index(element)
    parent.remove(element)
    parent.insert(index, signed)


def sign_root(
    root: etree._Element,
    key: rsa.RSAPrivateKey,
    cert_pem: bytes,
    reference_uri: str,
    signature_algorithm: str = "rsa-sha256",
    digest_algorithm: str = "sha256",
) -> etree._Element:
    return signed_element(
        root, key, cert_pem, reference_uri, signature_algorithm, digest_algorithm
    )


def to_xml(root: etree._Element) -> str:
    return etree.tostring(root, xml_declaration=False, encoding="UTF-8").decode()


def assertion_xml(
    *,
    assertion_id: str = "_assert-valid-1",
    recipient: str = SP_ACS,
    in_response_to: str | None = "_req-valid-1",
    audience: str | None = SP_ENTITY,
    not_before: str = "2026-01-15T11:59:00Z",
    not_on_or_after: str = "2026-01-15T12:04:00Z",
    issue_instant: str = "2026-01-15T11:59:30Z",
    session_index: str = "_sess-valid-1",
    issuer: str = IDP_ENTITY,
    name_id: str = "alice@example.test",
    name_qualifier: str | None = None,
    sp_name_qualifier: str | None = None,
    sp_provided_id: str | None = None,
    mail: str = "alice@example.test",
    display_name: str = "Alice Example",
) -> str:
    irt = f' InResponseTo="{in_response_to}"' if in_response_to is not None else ""
    qualifiers = ""
    if name_qualifier is not None:
        qualifiers += f' NameQualifier="{name_qualifier}"'
    if sp_name_qualifier is not None:
        qualifiers += f' SPNameQualifier="{sp_name_qualifier}"'
    if sp_provided_id is not None:
        qualifiers += f' SPProvidedID="{sp_provided_id}"'
    if audience is None:
        conditions = (
            f'<saml:Conditions NotBefore="{not_before}" NotOnOrAfter="{not_on_or_after}"/>'
        )
    else:
        conditions = (
            f'<saml:Conditions NotBefore="{not_before}" NotOnOrAfter="{not_on_or_after}">'
            f"<saml:AudienceRestriction><saml:Audience>{audience}</saml:Audience></saml:AudienceRestriction>"
            "</saml:Conditions>"
        )
    return (
        f'<saml:Assertion xmlns:saml="{NS_ASSERTION}" ID="{assertion_id}" Version="2.0" IssueInstant="{issue_instant}">'
        f"<saml:Issuer>{issuer}</saml:Issuer>"
        "<saml:Subject>"
        f'<saml:NameID Format="{NAMEID_EMAIL}"{qualifiers}>{name_id}</saml:NameID>'
        '<saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer">'
        f'<saml:SubjectConfirmationData NotOnOrAfter="{not_on_or_after}" Recipient="{recipient}"{irt}/>'
        "</saml:SubjectConfirmation>"
        "</saml:Subject>"
        f"{conditions}"
        f'<saml:AuthnStatement AuthnInstant="{issue_instant}" SessionIndex="{session_index}" SessionNotOnOrAfter="2026-01-15T20:00:00Z">'
        "<saml:AuthnContext><saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport</saml:AuthnContextClassRef></saml:AuthnContext>"
        "</saml:AuthnStatement>"
        "<saml:AttributeStatement>"
        f'<saml:Attribute Name="mail"><saml:AttributeValue>{mail}</saml:AttributeValue></saml:Attribute>'
        '<saml:Attribute Name="givenName"><saml:AttributeValue>Alice</saml:AttributeValue></saml:Attribute>'
        '<saml:Attribute Name="sn"><saml:AttributeValue>Example</saml:AttributeValue></saml:Attribute>'
        f'<saml:Attribute Name="displayName"><saml:AttributeValue>{display_name}</saml:AttributeValue></saml:Attribute>'
        '<saml:Attribute Name="memberOf"><saml:AttributeValue>staff</saml:AttributeValue><saml:AttributeValue>admins</saml:AttributeValue></saml:Attribute>'
        "</saml:AttributeStatement>"
        "</saml:Assertion>"
    )


def response_xml(
    assertion: str,
    *,
    response_id: str = "_resp-valid-1",
    in_response_to: str | None = "_req-valid-1",
    destination: str = SP_ACS,
    issue_instant: str = "2026-01-15T11:59:30Z",
    issuer: str = IDP_ENTITY,
) -> str:
    irt = f' InResponseTo="{in_response_to}"' if in_response_to is not None else ""
    return (
        f'<samlp:Response xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" ID="{response_id}" Version="2.0" IssueInstant="{issue_instant}" Destination="{destination}"{irt}>'
        f"<saml:Issuer>{issuer}</saml:Issuer>"
        f'<samlp:Status><samlp:StatusCode Value="{STATUS_SUCCESS}"/></samlp:Status>'
        f"{assertion}"
        "</samlp:Response>"
    )


def parse(xml: str) -> etree._Element:
    return etree.fromstring(xml.encode("utf-8"))


ASSERTION_TAG = f"{{{NS_ASSERTION}}}Assertion"
SIGNATURE_TAG = f"{{{NS_DSIG}}}Signature"


def sign_assertion_response(
    key: rsa.RSAPrivateKey,
    cert_pem: bytes,
    *,
    assertion_args: dict | None = None,
    response_args: dict | None = None,
    signature_algorithm: str = "rsa-sha256",
    digest_algorithm: str = "sha256",
) -> str:
    assertion_args = assertion_args or {}
    response_args = response_args or {}
    assertion_id = assertion_args.get("assertion_id", "_assert-valid-1")
    root = parse(
        response_xml(
            assertion_xml(**assertion_args),
            **response_args,
        )
    )
    assertion = root.find(ASSERTION_TAG)
    sign_subtree(
        root,
        assertion,
        key,
        cert_pem,
        f"#{assertion_id}",
        signature_algorithm,
        digest_algorithm,
    )
    return to_xml(root)


def sign_response_response(
    key: rsa.RSAPrivateKey,
    cert_pem: bytes,
    *,
    assertion_args: dict | None = None,
    response_args: dict | None = None,
    signature_algorithm: str = "rsa-sha256",
    digest_algorithm: str = "sha256",
) -> str:
    assertion_args = assertion_args or {}
    response_args = response_args or {}
    response_id = response_args.get("response_id", "_resp-signed-1")
    root = parse(
        response_xml(
            assertion_xml(**assertion_args),
            **response_args,
        )
    )
    signed = sign_root(
        root,
        key,
        cert_pem,
        f"#{response_id}",
        signature_algorithm,
        digest_algorithm,
    )
    return to_xml(signed)


def sign_sha1_response(key: rsa.RSAPrivateKey, cert_pem: bytes) -> str:
    """A correct RSA-SHA1 + SHA-1 enveloped XML signature (signxml >= 5 refuses SHA-1)."""
    assertion_id = "_assert-valid-1"
    root = parse(response_xml(assertion_xml()))
    assertion = root.find(ASSERTION_TAG)
    assertion_c14n = etree.tostring(assertion, method="c14n", exclusive=True)
    digest = base64.b64encode(hashlib.sha1(assertion_c14n).digest()).decode()
    signed_info_xml = (
        f'<ds:SignedInfo xmlns:ds="{NS_DSIG}">'
        f'<ds:CanonicalizationMethod Algorithm="{EXC_C14N}"/>'
        '<ds:SignatureMethod Algorithm="http://www.w3.org/2000/09/xmldsig#rsa-sha1"/>'
        f'<ds:Reference URI="#{assertion_id}">'
        '<ds:Transforms><ds:Transform Algorithm="http://www.w3.org/2000/09/xmldsig#enveloped-signature"/>'
        '<ds:Transform Algorithm="http://www.w3.org/2001/10/xml-exc-c14n#"/></ds:Transforms>'
        '<ds:DigestMethod Algorithm="http://www.w3.org/2000/09/xmldsig#sha1"/>'
        f"<ds:DigestValue>{digest}</ds:DigestValue></ds:Reference></ds:SignedInfo>"
    )
    signed_info_c14n = etree.tostring(
        etree.fromstring(signed_info_xml.encode()),
        method="c14n",
        exclusive=True,
    )
    signature = key.sign(signed_info_c14n, asym_padding.PKCS1v15(), hashes.SHA1())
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
    return to_xml(root)


def mutate_evil(assertion: etree._Element) -> None:
    name_id = assertion.find(f".//{{{NS_ASSERTION}}}NameID")
    name_id.text = "mallory@evil.test"
    for attr in assertion.findall(f".//{{{NS_ASSERTION}}}Attribute"):
        if attr.get("Name") == "mail":
            attr.find(f"{{{NS_ASSERTION}}}AttributeValue").text = "mallory@evil.test"


def remove_signatures(element: etree._Element) -> None:
    for sig in element.findall(f".//{SIGNATURE_TAG}"):
        sig.getparent().remove(sig)


def build_xsw_evils(
    idp_key: rsa.RSAPrivateKey, idp_cert: bytes
) -> None:
    base_assertion = sign_assertion_response(idp_key, idp_cert)
    base_response = sign_response_response(
        idp_key,
        idp_cert,
        assertion_args={
            "assertion_id": "_assert-signed-1",
            "in_response_to": "_req-valid-2",
        },
        response_args={"response_id": "_resp-signed-1", "in_response_to": "_req-valid-2"},
    )

    # XSW3: evil unsigned Assertion before the original signed Assertion.
    root = parse(base_assertion)
    original = root.find(ASSERTION_TAG)
    evil = etree.fromstring(etree.tostring(original))
    remove_signatures(evil)
    mutate_evil(evil)
    evil.set("ID", "_evil_assertion_ID")
    root.insert(root.index(original), evil)
    write("xsw3.xml", to_xml(root))

    # XSW4: evil unsigned Assertion wraps the original signed Assertion.
    root = parse(base_assertion)
    original = root.find(ASSERTION_TAG)
    evil = etree.fromstring(etree.tostring(original))
    remove_signatures(evil)
    mutate_evil(evil)
    evil.set("ID", "_evil_assertion_ID")
    root.append(evil)
    root.remove(original)
    evil.append(original)
    write("xsw4.xml", to_xml(root))

    # XSW5: original mutated (evil, keeps Signature, ID changed); unsigned good
    # clone with the original ID appended to the Response.
    root = parse(base_assertion)
    original = root.find(ASSERTION_TAG)
    clone = etree.fromstring(etree.tostring(original))
    remove_signatures(clone)
    mutate_evil(original)
    original.set("ID", "_evil_assertion_ID")
    root.append(clone)
    write("xsw5.xml", to_xml(root))

    # XSW6: same, but the unsigned good clone sits inside the Signature.
    root = parse(base_assertion)
    original = root.find(ASSERTION_TAG)
    clone = etree.fromstring(etree.tostring(original))
    remove_signatures(clone)
    mutate_evil(original)
    original.set("ID", "_evil_assertion_ID")
    sig = original.find(SIGNATURE_TAG)
    sig.append(clone)
    write("xsw6.xml", to_xml(root))

    # XSW7: evil unsigned clone in Extensions before the signed Assertion;
    # duplicate ID (no rename).
    root = parse(base_assertion)
    original = root.find(ASSERTION_TAG)
    evil = etree.fromstring(etree.tostring(original))
    remove_signatures(evil)
    mutate_evil(evil)
    extensions = etree.Element(f"{{{NS_PROTOCOL}}}Extensions")
    extensions.append(evil)
    root.insert(root.index(original), extensions)
    write("xsw7.xml", to_xml(root))

    # XSW8: original mutated (evil); unsigned good clone inside ds:Object in
    # the original Signature; duplicate ID.
    root = parse(base_assertion)
    original = root.find(ASSERTION_TAG)
    clone = etree.fromstring(etree.tostring(original))
    remove_signatures(clone)
    obj = etree.SubElement(original.find(SIGNATURE_TAG), f"{{{NS_DSIG}}}Object")
    obj.append(clone)
    mutate_evil(original)
    write("xsw8.xml", to_xml(root))

    # XSW1: Response-signed base. Evil Response root (renamed) keeps the
    # Signature; the unsigned good clone with the original ID is inside it.
    root = parse(base_response)
    clone = etree.fromstring(etree.tostring(root))
    remove_signatures(clone)
    mutate_evil(root.find(ASSERTION_TAG))
    root.set("ID", "_evil_response_ID")
    root.find(SIGNATURE_TAG).append(clone)
    write("xsw1.xml", to_xml(root))

    # XSW2: same, but the unsigned good clone with the original ID is a
    # sibling before the Signature.
    root = parse(base_response)
    clone = etree.fromstring(etree.tostring(root))
    remove_signatures(clone)
    mutate_evil(root.find(ASSERTION_TAG))
    root.set("ID", "_evil_response_ID")
    sig = root.find(SIGNATURE_TAG)
    root.insert(root.index(sig), clone)
    write("xsw2.xml", to_xml(root))


def encrypt_assertion(assertion_xml_text: str, sp_cert_pem: bytes) -> str:
    sp_cert = x509.load_pem_x509_certificate(sp_cert_pem)
    public_key = sp_cert.public_key()
    key = os.urandom(32)
    iv = os.urandom(16)
    pad_len = 16 - (len(assertion_xml_text.encode("utf-8")) % 16)
    padded = assertion_xml_text.encode("utf-8") + bytes([pad_len]) * pad_len
    cipher = Cipher(algorithms.AES(key), modes.CBC(iv))
    encryptor = cipher.encryptor()
    encrypted = encryptor.update(padded) + encryptor.finalize()
    wrapped = public_key.encrypt(
        key,
        asym_padding.OAEP(
            mgf=asym_padding.MGF1(algorithm=hashes.SHA1()),
            algorithm=hashes.SHA1(),
            label=None,
        ),
    )
    data_b64 = base64.b64encode(iv + encrypted).decode()
    key_b64 = base64.b64encode(wrapped).decode()
    return (
        f'<saml:EncryptedAssertion xmlns:saml="{NS_ASSERTION}">'
        f'<xenc:EncryptedData xmlns:xenc="{NS_XENC}" Type="http://www.w3.org/2001/04/xmlenc#Element">'
        '<xenc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/>'
        f'<ds:KeyInfo xmlns:ds="{NS_DSIG}">'
        "<xenc:EncryptedKey>"
        '<xenc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#rsa-oaep-mgf1p"/>'
        f"<xenc:CipherData><xenc:CipherValue>{key_b64}</xenc:CipherValue></xenc:CipherData>"
        "</xenc:EncryptedKey>"
        "</ds:KeyInfo>"
        f"<xenc:CipherData><xenc:CipherValue>{data_b64}</xenc:CipherValue></xenc:CipherData>"
        "</xenc:EncryptedData>"
        "</saml:EncryptedAssertion>"
    )


def redirect_query(
    param_name: str,
    xml_text: str,
    key: rsa.RSAPrivateKey,
    relay_state: str | None = None,
) -> str:
    deflate = zlib.compressobj(9, zlib.DEFLATED, -15)
    compressed = deflate.compress(xml_text.encode("utf-8")) + deflate.flush()
    encoded = urllib.parse.quote(base64.b64encode(compressed).decode(), safe="")
    pairs = [(param_name, encoded)]
    if relay_state is not None:
        pairs.append(("RelayState", urllib.parse.quote(relay_state, safe="")))
    pairs.append(("SigAlg", urllib.parse.quote(RSA_SHA256, safe="")))
    to_sign = "&".join(f"{name}={value}" for name, value in pairs)
    signature = key.sign(to_sign.encode("ascii"), asym_padding.PKCS1v15(), hashes.SHA256())
    pairs.append(("Signature", urllib.parse.quote(base64.b64encode(signature).decode(), safe="")))
    return "&".join(f"{name}={value}" for name, value in pairs)


def build_logout(
    idp_key: rsa.RSAPrivateKey, idp_cert: bytes
) -> None:
    # IdP-initiated LogoutRequest over Redirect.
    logout_request = (
        f'<samlp:LogoutRequest xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" '
        f'ID="_logout-req-idp-1" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" '
        f'Destination="{SP_SLO}">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        f'<saml:NameID Format="{NAMEID_EMAIL}">alice@example.test</saml:NameID>'
        "<samlp:SessionIndex>_sess-valid-1</samlp:SessionIndex>"
        "</samlp:LogoutRequest>"
    )
    write(
        "logout_request_redirect.txt",
        redirect_query("SAMLRequest", logout_request, idp_key, "logout-state-1"),
    )

    # SP-initiated logout answer: IdP LogoutResponse over Redirect.
    logout_response = (
        f'<samlp:LogoutResponse xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" '
        f'ID="_logout-resp-idp-1" Version="2.0" IssueInstant="2026-01-15T11:59:40Z" '
        f'InResponseTo="_logout-req-1" Destination="{SP_SLO}">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        f'<samlp:Status><samlp:StatusCode Value="{STATUS_SUCCESS}"/></samlp:Status>'
        "</samlp:LogoutResponse>"
    )
    write(
        "logout_response_redirect.txt",
        redirect_query("SAMLResponse", logout_response, idp_key, "sp-logout-state"),
    )

    # Second LogoutResponse for the same pending request, with a new ID
    # (proves the pending LogoutRequest ID itself is single-use).
    logout_response_second = logout_response.replace(
        'ID="_logout-resp-idp-1"', 'ID="_logout-resp-idp-r2"'
    )
    write(
        "logout_response_redirect_second.txt",
        redirect_query(
            "SAMLResponse", logout_response_second, idp_key, "sp-logout-state"
        ),
    )

    # IdP-initiated LogoutRequest whose NameID carries qualifiers.
    qualifiers = (
        f'NameQualifier="https://idp.example.test/ns" '
        f'SPNameQualifier="{SP_ENTITY}" SPProvidedID="local-alice"'
    )
    logout_request_qualifiers = (
        f'<samlp:LogoutRequest xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" '
        f'ID="_logout-req-idp-q1" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" '
        f'Destination="{SP_SLO}">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        f'<saml:NameID Format="{NAMEID_EMAIL}" {qualifiers}>alice@example.test</saml:NameID>'
        "<samlp:SessionIndex>_sess-valid-1</samlp:SessionIndex>"
        "</samlp:LogoutRequest>"
    )
    write(
        "logout_request_qualifiers_redirect.txt",
        redirect_query(
            "SAMLRequest", logout_request_qualifiers, idp_key, None
        ),
    )

    # Signed LogoutRequest over HTTP-POST.
    post_request = (
        f'<samlp:LogoutRequest xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" '
        f'ID="_logout-req-idp-2" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" '
        f'Destination="{SP_SLO}">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        '<saml:NameID Format="urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress">alice@example.test</saml:NameID>'
        "<samlp:SessionIndex>_sess-valid-1</samlp:SessionIndex>"
        "</samlp:LogoutRequest>"
    )
    root = parse(post_request)
    signed = sign_root(root, idp_key, idp_cert, "#_logout-req-idp-2")
    write("logout_request_post.xml", to_xml(signed))

    # Signed LogoutResponse over HTTP-POST.
    post_response = (
        f'<samlp:LogoutResponse xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" '
        f'ID="_logout-resp-idp-2" Version="2.0" IssueInstant="2026-01-15T11:59:40Z" '
        f'InResponseTo="_logout-req-2" Destination="{SP_SLO}">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        f'<samlp:Status><samlp:StatusCode Value="{STATUS_SUCCESS}"/></samlp:Status>'
        "</samlp:LogoutResponse>"
    )
    root = parse(post_response)
    signed = sign_root(root, idp_key, idp_cert, "#_logout-resp-idp-2")
    write("logout_response_post.xml", to_xml(signed))

    # Unsigned LogoutRequest over Redirect (must be refused).
    write(
        "logout_request_unsigned_redirect.txt",
        redirect_query("SAMLRequest", logout_request, idp_key, None).split("&SigAlg=")[0],
    )


def main() -> None:
    idp_key, idp_cert = make_key_and_cert("idp.example.test test only", "idp")
    idp2_key, idp2_cert = make_key_and_cert("idp2.example.test test only", "idp2")
    sp_key, sp_cert = make_key_and_cert("sp.example.test test only", "sp")

    # 1. Valid response, assertion signed.
    valid = sign_assertion_response(idp_key, idp_cert)
    write("response_assertion_signed.xml", valid)

    # 1b. Another valid response for the same InResponseTo, with new IDs
    # (proves the pending request ID itself is single-use).
    write(
        "response_assertion_signed_second.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={"assertion_id": "_assert-valid-2"},
            response_args={"response_id": "_resp-valid-2"},
        ),
    )

    # 2. Valid response, Response signed, assertion not signed.
    write(
        "response_response_signed.xml",
        sign_response_response(
            idp_key,
            idp_cert,
            assertion_args={"assertion_id": "_assert-signed-1", "in_response_to": "_req-valid-2"},
            response_args={"response_id": "_resp-signed-1", "in_response_to": "_req-valid-2"},
        ),
    )

    # 3. Valid unsolicited (IdP-initiated) response, assertion signed.
    write(
        "response_unsolicited.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={
                "assertion_id": "_assert-unsolicited-1",
                "in_response_to": None,
                "session_index": "_sess-unsolicited-1",
            },
            response_args={
                "response_id": "_resp-unsolicited-1",
                "in_response_to": None,
            },
        ),
    )

    # 4. Comment inside NameID, inserted after signing (same signed bytes otherwise).
    comment = valid.replace(
        f'>{("alice@example.test")}</saml:NameID>',
        ">alice@<!--comment-->example.test</saml:NameID>",
        1,
    )
    assert comment != valid
    write("response_comment_nameid.xml", comment)

    # 5. No signature.
    write(
        "response_unsigned.xml",
        response_xml(assertion_xml()),
    )

    # 6. Signed by another certificate (not in settings).
    write(
        "response_other_cert.xml",
        sign_assertion_response(idp2_key, idp2_cert),
    )

    # 7. Attribute changed after signing.
    changed = valid.replace("Alice Example", "Mallory Example", 1)
    assert changed != valid
    write("response_changed_attribute.xml", changed)

    # 8. Old response (time window well before the fixed now).
    write(
        "response_expired.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={
                "assertion_id": "_assert-expired-1",
                "not_before": "2026-01-15T10:00:00Z",
                "not_on_or_after": "2026-01-15T10:05:00Z",
                "issue_instant": "2026-01-15T10:00:30Z",
                "in_response_to": "_req-expired-1",
            },
            response_args={
                "response_id": "_resp-expired-1",
                "issue_instant": "2026-01-15T10:00:30Z",
                "in_response_to": "_req-expired-1",
            },
        ),
    )

    # 8b. NotBefore 30 seconds after the fixed now (inside the default 120s skew).
    write(
        "response_future_not_before.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={
                "assertion_id": "_assert-future-1",
                "not_before": "2026-01-15T12:00:30Z",
                "not_on_or_after": "2026-01-15T12:10:00Z",
                "in_response_to": "_req-future-1",
            },
            response_args={
                "response_id": "_resp-future-1",
                "in_response_to": "_req-future-1",
            },
        ),
    )

    # 8c. Signed assertion that omits AudienceRestriction (must be refused).
    write(
        "response_no_audience.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={
                "assertion_id": "_assert-noaud-1",
                "audience": None,
                "in_response_to": "_req-noaud-1",
            },
            response_args={
                "response_id": "_resp-noaud-1",
                "in_response_to": "_req-noaud-1",
            },
        ),
    )

    # 8d. Empty mail attribute; Claims.email falls back to the NameID.
    write(
        "response_empty_mail.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={
                "assertion_id": "_assert-empty-1",
                "in_response_to": "_req-empty-1",
                "mail": "",
            },
            response_args={
                "response_id": "_resp-empty-1",
                "in_response_to": "_req-empty-1",
            },
        ),
    )

    # 8e. NameID with NameQualifier, SPNameQualifier, SPProvidedID.
    write(
        "response_nameid_qualifiers.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={
                "assertion_id": "_assert-qual-1",
                "in_response_to": "_req-qual-1",
                "name_qualifier": "https://idp.example.test/ns",
                "sp_name_qualifier": SP_ENTITY,
                "sp_provided_id": "local-alice",
            },
            response_args={
                "response_id": "_resp-qual-1",
                "in_response_to": "_req-qual-1",
            },
        ),
    )

    # 9. Wrong audience.
    write(
        "response_wrong_audience.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={"audience": "https://other.example.test/metadata"},
        ),
    )

    # 10. Wrong recipient in SubjectConfirmationData.
    write(
        "response_wrong_recipient.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={"recipient": "https://other.example.test/acs"},
        ),
    )

    # 11. Wrong issuer.
    write(
        "response_wrong_issuer.xml",
        sign_assertion_response(
            idp_key,
            idp_cert,
            assertion_args={"issuer": "https://other-idp.example.test/metadata"},
            response_args={"issuer": "https://other-idp.example.test/metadata"},
        ),
    )

    # 12. SHA-1 signature and digest (must be refused).
    write("response_sha1.xml", sign_sha1_response(idp_key, idp_cert))

    # 13. Encrypted assertion: inner assertion signed, encrypted for SP cert,
    # outer Response signed.
    inner = parse(assertion_xml(assertion_id="_assert-enc-1"))
    inner_signed = signed_element(inner, idp_key, idp_cert, "#_assert-enc-1")
    encrypted = encrypt_assertion(to_xml(inner_signed), sp_cert)
    outer = parse(
        response_xml(
            encrypted,
            response_id="_resp-enc-1",
            in_response_to="_req-valid-1",
        )
    )
    outer_signed = sign_root(outer, idp_key, idp_cert, "#_resp-enc-1")
    write("response_encrypted.xml", to_xml(outer_signed))

    # 14. Entity bomb and outside entity.
    bomb = (
        '<?xml version="1.0"?>'
        '<!DOCTYPE samlp:Response ['
        '<!ENTITY a "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa">'
        '<!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">'
        '<!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">'
        '<!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;">'
        ']><samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" ID="_bomb" Version="2.0" IssueInstant="2026-01-15T11:59:30Z">'
        "<samlp:Status><samlp:StatusCode Value=\"urn:oasis:names:tc:SAML:2.0:status:Success\"/></samlp:Status>"
        "<samlp:Extensions>&d;</samlp:Extensions></samlp:Response>"
    )
    write("response_entity_bomb.xml", bomb)
    xxe = (
        '<?xml version="1.0"?>'
        '<!DOCTYPE samlp:Response [<!ENTITY outside SYSTEM "file:///etc/hostname">]>'
        '<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" ID="_xxe" Version="2.0" IssueInstant="2026-01-15T11:59:30Z">'
        "<samlp:Status><samlp:StatusCode Value=\"urn:oasis:names:tc:SAML:2.0:status:Success\"/></samlp:Status>"
        "<samlp:Extensions>&outside;</samlp:Extensions></samlp:Response>"
    )
    write("response_external_entity.xml", xxe)

    # 15. The 8 signature-wrapping forms.
    build_xsw_evils(idp_key, idp_cert)

    # 16. Logout messages.
    build_logout(idp_key, idp_cert)

    print("data files written to", HERE)


if __name__ == "__main__":
    main()
