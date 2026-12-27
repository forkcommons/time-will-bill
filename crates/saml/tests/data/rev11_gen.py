"""Review rev11 proof data: encrypted assertion signed with weak algorithms hidden from the
XML algorithm scan of crates/saml/src/lib.rs `profile_for`. Test-only placeholders in example.test.
"""
from __future__ import annotations

import base64
import hashlib
import os
from pathlib import Path

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec, padding as asym_padding
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from lxml import etree

HERE = Path(__file__).resolve().parent
IDP_ENTITY = "https://idp.example.test/metadata"
SP_ENTITY = "https://sp.example.test/auth/saml/metadata"
SP_ACS = "https://sp.example.test/auth/saml/acs"
NS_PROTOCOL = "urn:oasis:names:tc:SAML:2.0:protocol"
NS_ASSERTION = "urn:oasis:names:tc:SAML:2.0:assertion"
NS_DSIG = "http://www.w3.org/2000/09/xmldsig#"
NS_XENC = "http://www.w3.org/2001/04/xmlenc#"
NAMEID_EMAIL = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress"
STATUS_SUCCESS = "urn:oasis:names:tc:SAML:2.0:status:Success"
RSA_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"
ECDSA_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256"
RSA_SHA1 = "http://www.w3.org/2000/09/xmldsig#rsa-sha1"
SHA1_DIGEST = "http://www.w3.org/2000/09/xmldsig#sha1"
SHA256_DIGEST = "http://www.w3.org/2001/04/xmlenc#sha256"
EXC_C14N = "http://www.w3.org/2001/10/xml-exc-c14n#"
ENVELOPED = "http://www.w3.org/2000/09/xmldsig#enveloped-signature"


def read(name: str) -> bytes:
    return (HERE / name).read_bytes()


def assertion_xml(assertion_id: str) -> str:
    return (
        f'<saml:Assertion xmlns:saml="{NS_ASSERTION}" ID="{assertion_id}" Version="2.0" IssueInstant="2026-01-15T11:59:30Z">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        "<saml:Subject>"
        f'<saml:NameID Format="{NAMEID_EMAIL}">alice@example.test</saml:NameID>'
        '<saml:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer">'
        f'<saml:SubjectConfirmationData NotOnOrAfter="2026-01-15T12:04:00Z" Recipient="{SP_ACS}" InResponseTo="_req-valid-1"/>'
        "</saml:SubjectConfirmation>"
        "</saml:Subject>"
        '<saml:Conditions NotBefore="2026-01-15T11:59:00Z" NotOnOrAfter="2026-01-15T12:04:00Z">'
        f"<saml:AudienceRestriction><saml:Audience>{SP_ENTITY}</saml:Audience></saml:AudienceRestriction>"
        "</saml:Conditions>"
        '<saml:AuthnStatement AuthnInstant="2026-01-15T11:59:30Z" SessionIndex="_sess-enc-r11" SessionNotOnOrAfter="2026-01-15T20:00:00Z">'
        "<saml:AuthnContext><saml:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport</saml:AuthnContextClassRef></saml:AuthnContext>"
        "</saml:AuthnStatement>"
        "<saml:AttributeStatement>"
        '<saml:Attribute Name="mail"><saml:AttributeValue>alice@example.test</saml:AttributeValue></saml:Attribute>'
        "</saml:AttributeStatement>"
        "</saml:Assertion>"
    )


def response_xml(assertion: str, response_id: str) -> str:
    return (
        f'<samlp:Response xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" ID="{response_id}" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" Destination="{SP_ACS}" InResponseTo="_req-valid-1">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        f'<samlp:Status><samlp:StatusCode Value="{STATUS_SUCCESS}"/></samlp:Status>'
        f"{assertion}"
        "</samlp:Response>"
    )


def signature_xml(
    element: etree._Element,
    element_id: str,
    algorithm_uri: str,
    digest_uri: str,
    digest_hash,
    sign_bytes,
    cert_pem: bytes,
) -> etree._Element:
    c14n = etree.tostring(element, method="c14n", exclusive=True)
    digest = base64.b64encode(digest_hash(c14n).digest()).decode()
    signed_info_xml = (
        f'<ds:SignedInfo xmlns:ds="{NS_DSIG}">'
        f'<ds:CanonicalizationMethod Algorithm="{EXC_C14N}"/>'
        f'<ds:SignatureMethod Algorithm="{algorithm_uri}"/>'
        f'<ds:Reference URI="#{element_id}">'
        f'<ds:Transforms><ds:Transform Algorithm="{ENVELOPED}"/>'
        f'<ds:Transform Algorithm="{EXC_C14N}"/></ds:Transforms>'
        f'<ds:DigestMethod Algorithm="{digest_uri}"/>'
        f"<ds:DigestValue>{digest}</ds:DigestValue></ds:Reference></ds:SignedInfo>"
    )
    signed_info_c14n = etree.tostring(
        etree.fromstring(signed_info_xml.encode()), method="c14n", exclusive=True
    )
    signature = sign_bytes(signed_info_c14n)
    cert_der = x509.load_pem_x509_certificate(cert_pem).public_bytes(serialization.Encoding.DER)
    cert_b64 = base64.b64encode(cert_der).decode()
    return etree.fromstring(
        (
            f'<ds:Signature xmlns:ds="{NS_DSIG}">{signed_info_xml}'
            f"<ds:SignatureValue>{base64.b64encode(signature).decode()}</ds:SignatureValue>"
            "<ds:KeyInfo><ds:X509Data>"
            f"<ds:X509Certificate>{cert_b64}</ds:X509Certificate>"
            "</ds:X509Data></ds:KeyInfo></ds:Signature>"
        ).encode()
    )


def sign_inner_assertion(rsa_key, rsa_cert: bytes, *, sha1: bool) -> str:
    assertion_id = "_assert-enc-r11"
    root = etree.fromstring(response_xml(assertion_xml(assertion_id), "_resp-tmp").encode())
    assertion = root.find(f"{{{NS_ASSERTION}}}Assertion")
    if sha1:
        algo, dig, dh, sign = (
            RSA_SHA1,
            SHA1_DIGEST,
            hashlib.sha1,
            lambda data: rsa_key.sign(data, asym_padding.PKCS1v15(), hashes.SHA1()),
        )
    else:
        algo, dig, dh, sign = (
            RSA_SHA256,
            SHA256_DIGEST,
            hashlib.sha256,
            lambda data: rsa_key.sign(data, asym_padding.PKCS1v15(), hashes.SHA256()),
        )
    sig = signature_xml(assertion, assertion_id, algo, dig, dh, sign, rsa_cert)
    assertion.insert(1, sig)
    return etree.tostring(assertion, encoding="UTF-8").decode()


def encrypt_assertion(assertion_xml_text: str, sp_cert_pem: bytes) -> str:
    public_key = x509.load_pem_x509_certificate(sp_cert_pem).public_key()
    key = os.urandom(32)
    iv = os.urandom(16)
    pad_len = 16 - (len(assertion_xml_text.encode("utf-8")) % 16)
    padded = assertion_xml_text.encode("utf-8") + bytes([pad_len]) * pad_len
    cipher = Cipher(algorithms.AES(key), modes.CBC(iv))
    encryptor = cipher.encryptor()
    encrypted = encryptor.update(padded) + encryptor.finalize()
    wrapped = public_key.encrypt(
        key,
        asym_padding.OAEP(mgf=asym_padding.MGF1(algorithm=hashes.SHA1()), algorithm=hashes.SHA1(), label=None),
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


def sign_outer_response(encrypted: str, *, ecdsa_key, ecdsa_cert: bytes) -> str:
    response_id = "_resp-enc-r11"
    root = etree.fromstring(response_xml(encrypted, response_id).encode())
    sig = signature_xml(
        root,
        response_id,
        ECDSA_SHA256,
        SHA256_DIGEST,
        hashlib.sha256,
        lambda data: ecdsa_key.sign(data, ec.ECDSA(hashes.SHA256())),
        ecdsa_cert,
    )
    root.insert(1, sig)
    return etree.tostring(root, encoding="UTF-8").decode()


def sign_outer_response_rsa(encrypted: str, rsa_key, rsa_cert: bytes) -> str:
    response_id = "_resp-enc-r11"
    root = etree.fromstring(response_xml(encrypted, response_id).encode())
    sig = signature_xml(
        root,
        response_id,
        RSA_SHA256,
        SHA256_DIGEST,
        hashlib.sha256,
        lambda data: rsa_key.sign(data, asym_padding.PKCS1v15(), hashes.SHA256()),
        rsa_cert,
    )
    root.insert(1, sig)
    return etree.tostring(root, encoding="UTF-8").decode()


def sign_root_xml(
    xml: str,
    element_id: str,
    algorithm_uri: str,
    digest_uri: str,
    digest_hash,
    sign_bytes,
    cert_pem: bytes,
) -> str:
    root = etree.fromstring(xml.encode())
    sig = signature_xml(root, element_id, algorithm_uri, digest_uri, digest_hash, sign_bytes, cert_pem)
    root.insert(1, sig)
    return etree.tostring(root, encoding="UTF-8").decode()


def logout_request_xml(request_id: str) -> str:
    return (
        f'<samlp:LogoutRequest xmlns:samlp="{NS_PROTOCOL}" xmlns:saml="{NS_ASSERTION}" '
        f'ID="{request_id}" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" '
        'Destination="https://sp.example.test/auth/saml/slo">'
        f"<saml:Issuer>{IDP_ENTITY}</saml:Issuer>"
        f'<saml:NameID Format="{NAMEID_EMAIL}">alice@example.test</saml:NameID>'
        "<samlp:SessionIndex>_sess-valid-1</samlp:SessionIndex>"
        "</samlp:LogoutRequest>"
    )


def main() -> None:
    rsa_key = serialization.load_pem_private_key(read("idp_key.pem"), password=None)
    rsa_cert = read("idp_cert.pem")
    ec_key = serialization.load_pem_private_key(read("idp_ecdsa_key.pem"), password=None)
    ec_cert = read("idp_ecdsa_cert.pem")
    sp_cert = read("sp_cert.pem")

    inner_sha1 = encrypt_assertion(sign_inner_assertion(rsa_key, rsa_cert, sha1=True), sp_cert)
    inner_sha256 = encrypt_assertion(sign_inner_assertion(rsa_key, rsa_cert, sha1=False), sp_cert)

    # Outer response signed with ECDSA-SHA256 (accepted by the new profile), inner signed RSA-SHA1.
    (HERE / "rev11_enc_ecdsa_outer_sha1_inner.xml").write_text(
        sign_outer_response(inner_sha1, ecdsa_key=ec_key, ecdsa_cert=ec_cert), encoding="utf-8"
    )
    # Outer response signed with RSA-SHA256 (strict profile), inner signed RSA-SHA1 (control: refused).
    (HERE / "rev11_enc_rsa_outer_sha1_inner.xml").write_text(
        sign_outer_response_rsa(inner_sha1, rsa_key, rsa_cert), encoding="utf-8"
    )
    # Outer response signed with ECDSA-SHA256, inner signed RSA-SHA256 (sanity: accepted).
    (HERE / "rev11_enc_ecdsa_outer_sha256_inner.xml").write_text(
        sign_outer_response(inner_sha256, ecdsa_key=ec_key, ecdsa_cert=ec_cert), encoding="utf-8"
    )

    # Algorithm mix in plaintext: ECDSA-SHA256 signed Response and RSA-SHA1 signed Assertion.
    # The scan sees both, so this must be refused.
    assertion_sha1 = sign_inner_assertion(rsa_key, rsa_cert, sha1=True)
    mixed = sign_outer_response(assertion_sha1, ecdsa_key=ec_key, ecdsa_cert=ec_cert)
    (HERE / "rev11_mixed_ecdsa_resp_sha1_assertion.xml").write_text(mixed, encoding="utf-8")

    # ECDSA response wrapping: an unsigned clone Assertion with another name before the signed one.
    ecdsa_valid = (HERE / "response_ecdsa.xml").read_text(encoding="utf-8")
    root = etree.fromstring(ecdsa_valid.encode())
    original = root.find(f"{{{NS_ASSERTION}}}Assertion")
    evil = etree.fromstring(etree.tostring(original))
    for sig in evil.findall(f"{{{NS_DSIG}}}Signature"):
        evil.remove(sig)
    evil.set("ID", "_evil_assertion_ID")
    evil.find(f".//{{{NS_ASSERTION}}}NameID").text = "mallory@example.test"
    for attr in evil.findall(f".//{{{NS_ASSERTION}}}Attribute"):
        if attr.get("Name") == "mail":
            attr.find(f"{{{NS_ASSERTION}}}AttributeValue").text = "mallory@example.test"
    root.insert(root.index(original), evil)
    (HERE / "rev11_ecdsa_xsw_duplicate_assertion.xml").write_text(
        etree.tostring(root, encoding="UTF-8").decode(), encoding="utf-8"
    )

    # LogoutRequest signed with ECDSA-SHA256 (accepted), tampered after signing (refused),
    # and signed with RSA-SHA1/SHA-1 (refused).
    req_id = "_logout-req-r11"
    logout_xml = logout_request_xml(req_id)
    ecdsa_logout = sign_root_xml(
        logout_xml,
        req_id,
        ECDSA_SHA256,
        SHA256_DIGEST,
        hashlib.sha256,
        lambda data: ec_key.sign(data, ec.ECDSA(hashes.SHA256())),
        ec_cert,
    )
    (HERE / "rev11_logout_request_ecdsa.xml").write_text(ecdsa_logout, encoding="utf-8")
    tampered = ecdsa_logout.replace(">alice@example.test<", ">mallory@evil.test<", 1)
    (HERE / "rev11_logout_request_ecdsa_tampered.xml").write_text(tampered, encoding="utf-8")
    sha1_logout = sign_root_xml(
        logout_xml,
        req_id,
        RSA_SHA1,
        SHA1_DIGEST,
        hashlib.sha1,
        lambda data: rsa_key.sign(data, asym_padding.PKCS1v15(), hashes.SHA1()),
        rsa_cert,
    )
    (HERE / "rev11_logout_request_sha1.xml").write_text(sha1_logout, encoding="utf-8")
    (HERE / "rev11_logout_request_unsigned.xml").write_text(logout_xml, encoding="utf-8")
    print("written")


if __name__ == "__main__":
    main()
