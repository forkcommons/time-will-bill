"""Review rev24 proof data for crates/saml tests.

Independent signer: cryptography + lxml, fixed clock 2026-01-15T12:00:00Z.
All names, addresses and keys are example.test placeholders.

The files reproduce the rev14 finding 1 attack (a decoy encrypted part in
Extensions hides a weak signature from the old whole-document pre-scan) and
its closed-rule variants, plus normal RSA/ECDSA signed and encrypted messages.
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
SP_SLO = "https://sp.example.test/auth/saml/slo"
NS_PROTOCOL = "urn:oasis:names:tc:SAML:2.0:protocol"
NS_ASSERTION = "urn:oasis:names:tc:SAML:2.0:assertion"
NS_DSIG = "http://www.w3.org/2000/09/xmldsig#"
NS_XENC = "http://www.w3.org/2001/04/xmlenc#"
NAMEID_EMAIL = "urn:oasis:names:tc:SAML:1.1:nameid-format:emailAddress"
STATUS_SUCCESS = "urn:oasis:names:tc:SAML:2.0:status:Success"
RSA_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#rsa-sha256"
RSA_SHA1 = "http://www.w3.org/2000/09/xmldsig#rsa-sha1"
ECDSA_SHA256 = "http://www.w3.org/2001/04/xmldsig-more#ecdsa-sha256"
SHA1_DIGEST = "http://www.w3.org/2000/09/xmldsig#sha1"
SHA256_DIGEST = "http://www.w3.org/2001/04/xmlenc#sha256"
EXC_C14N = "http://www.w3.org/2001/10/xml-exc-c14n#"
ENVELOPED = "http://www.w3.org/2000/09/xmldsig#enveloped-signature"


def read(name: str) -> bytes:
    return (HERE / name).read_bytes()


def write(name: str, text: str) -> None:
    (HERE / name).write_text(text, encoding="utf-8")


def assertion_xml(
    assertion_id: str,
    *,
    p_saml: str = "saml",
    in_response_to: str = "_req-valid-1",
    name_id: str = "alice@example.test",
    session_index: str = "_sess-rev24-1",
    tail_comment: str = "",
) -> str:
    return (
        f'<{p_saml}:Assertion xmlns:{p_saml}="{NS_ASSERTION}" ID="{assertion_id}" Version="2.0" IssueInstant="2026-01-15T11:59:30Z">'
        f"<{p_saml}:Issuer>{IDP_ENTITY}</{p_saml}:Issuer>"
        f"<{p_saml}:Subject>"
        f'<{p_saml}:NameID Format="{NAMEID_EMAIL}">{name_id}</{p_saml}:NameID>'
        f'<{p_saml}:SubjectConfirmation Method="urn:oasis:names:tc:SAML:2.0:cm:bearer">'
        f'<{p_saml}:SubjectConfirmationData NotOnOrAfter="2026-01-15T12:04:00Z" Recipient="{SP_ACS}" InResponseTo="{in_response_to}"/>'
        f"</{p_saml}:SubjectConfirmation>"
        f"</{p_saml}:Subject>"
        f'<{p_saml}:Conditions NotBefore="2026-01-15T11:59:00Z" NotOnOrAfter="2026-01-15T12:04:00Z">'
        f"<{p_saml}:AudienceRestriction><{p_saml}:Audience>{SP_ENTITY}</{p_saml}:Audience></{p_saml}:AudienceRestriction>"
        f"</{p_saml}:Conditions>"
        f'<{p_saml}:AuthnStatement AuthnInstant="2026-01-15T11:59:30Z" SessionIndex="{session_index}" SessionNotOnOrAfter="2026-01-15T20:00:00Z">'
        f"<{p_saml}:AuthnContext><{p_saml}:AuthnContextClassRef>urn:oasis:names:tc:SAML:2.0:ac:classes:PasswordProtectedTransport</{p_saml}:AuthnContextClassRef></{p_saml}:AuthnContext>"
        f"</{p_saml}:AuthnStatement>"
        f"<{p_saml}:AttributeStatement>"
        f'<{p_saml}:Attribute Name="mail"><{p_saml}:AttributeValue>{name_id}</{p_saml}:AttributeValue></{p_saml}:Attribute>'
        f"</{p_saml}:AttributeStatement>"
        f"{tail_comment}"
        f"</{p_saml}:Assertion>"
    )


def c14n_exclusive(node: etree._Element) -> bytes:
    # Exclusive C14N without comments, matching the signature transform.
    return etree.tostring(node, method="c14n", exclusive=True, with_comments=False)


def signature_xml(
    element: etree._Element,
    element_id: str,
    algorithm_uri: str,
    digest_uri: str,
    digest_hash,
    sign_bytes,
    cert_pem: bytes,
    *,
    p_ds: str = "ds",
) -> etree._Element:
    c14n = c14n_exclusive(element)
    digest = base64.b64encode(digest_hash(c14n).digest()).decode()
    signed_info_xml = (
        f'<{p_ds}:SignedInfo xmlns:{p_ds}="{NS_DSIG}">'
        f'<{p_ds}:CanonicalizationMethod Algorithm="{EXC_C14N}"/>'
        f'<{p_ds}:SignatureMethod Algorithm="{algorithm_uri}"/>'
        f'<{p_ds}:Reference URI="#{element_id}">'
        f'<{p_ds}:Transforms><{p_ds}:Transform Algorithm="{ENVELOPED}"/>'
        f'<{p_ds}:Transform Algorithm="{EXC_C14N}"/></{p_ds}:Transforms>'
        f'<{p_ds}:DigestMethod Algorithm="{digest_uri}"/>'
        f"<{p_ds}:DigestValue>{digest}</{p_ds}:DigestValue></{p_ds}:Reference></{p_ds}:SignedInfo>"
    )
    signed_info_c14n = c14n_exclusive(etree.fromstring(signed_info_xml.encode()))
    signature = sign_bytes(signed_info_c14n)
    cert_der = x509.load_pem_x509_certificate(cert_pem).public_bytes(
        serialization.Encoding.DER
    )
    cert_b64 = base64.b64encode(cert_der).decode()
    return etree.fromstring(
        (
            f'<{p_ds}:Signature xmlns:{p_ds}="{NS_DSIG}">{signed_info_xml}'
            f"<{p_ds}:SignatureValue>{base64.b64encode(signature).decode()}</{p_ds}:SignatureValue>"
            f"<{p_ds}:KeyInfo><{p_ds}:X509Data>"
            f"<{p_ds}:X509Certificate>{cert_b64}</{p_ds}:X509Certificate>"
            f"</{p_ds}:X509Data></{p_ds}:KeyInfo></{p_ds}:Signature>"
        ).encode()
    )


def rsa_signer(rsa_key, cert_pem: bytes, *, sha1: bool = False, p_ds: str = "ds"):
    if sha1:
        return (
            RSA_SHA1,
            SHA1_DIGEST,
            hashlib.sha1,
            lambda data: rsa_key.sign(data, asym_padding.PKCS1v15(), hashes.SHA1()),
            cert_pem,
            p_ds,
        )
    return (
        RSA_SHA256,
        SHA256_DIGEST,
        hashlib.sha256,
        lambda data: rsa_key.sign(data, asym_padding.PKCS1v15(), hashes.SHA256()),
        cert_pem,
        p_ds,
    )


def ecdsa_signer(ec_key, cert_pem: bytes, *, p_ds: str = "ds"):
    return (
        ECDSA_SHA256,
        SHA256_DIGEST,
        hashlib.sha256,
        lambda data: ec_key.sign(data, ec.ECDSA(hashes.SHA256())),
        cert_pem,
        p_ds,
    )


def sign_element(
    node: etree._Element,
    node_id: str,
    signer: tuple,
) -> etree._Element:
    algorithm_uri, digest_uri, digest_hash, sign_bytes, cert_pem, p_ds = signer
    sig = signature_xml(
        node, node_id, algorithm_uri, digest_uri, digest_hash, sign_bytes, cert_pem, p_ds=p_ds
    )
    node.insert(1, sig)
    return node


def sign_assertion(xml_text: str, assertion_id: str, signer: tuple) -> str:
    root = etree.fromstring(xml_text.encode())
    sign_element(root, assertion_id, signer)
    return etree.tostring(root, encoding="UTF-8").decode()


def sign_root(xml_text: str, root_id: str, signer: tuple) -> str:
    root = etree.fromstring(xml_text.encode())
    sign_element(root, root_id, signer)
    return etree.tostring(root, encoding="UTF-8").decode()


def encrypted_data_xml(
    plaintext: str,
    sp_cert_pem: bytes,
    *,
    p_xenc: str = "xenc",
    p_ds: str = "ds",
    declarations: bool = True,
) -> str:
    public_key = x509.load_pem_x509_certificate(sp_cert_pem).public_key()
    key = os.urandom(32)
    iv = os.urandom(16)
    raw = plaintext.encode("utf-8")
    pad_len = 16 - (len(raw) % 16)
    padded = raw + bytes([pad_len]) * pad_len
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
    ns = ""
    if declarations:
        ns = f' xmlns:{p_xenc}="{NS_XENC}" xmlns:{p_ds}="{NS_DSIG}"'
    return (
        f'<{p_xenc}:EncryptedData{ns} Type="http://www.w3.org/2001/04/xmlenc#Element">'
        f'<{p_xenc}:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/>'
        f"<{p_ds}:KeyInfo>"
        f"<{p_xenc}:EncryptedKey>"
        f'<{p_xenc}:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#rsa-oaep-mgf1p"/>'
        f"<{p_xenc}:CipherData><{p_xenc}:CipherValue>{key_b64}</{p_xenc}:CipherValue></{p_xenc}:CipherData>"
        f"</{p_xenc}:EncryptedKey>"
        f"</{p_ds}:KeyInfo>"
        f"<{p_xenc}:CipherData><{p_xenc}:CipherValue>{data_b64}</{p_xenc}:CipherValue></{p_xenc}:CipherData>"
        f"</{p_xenc}:EncryptedData>"
    )


def encrypted_assertion_xml(
    assertion_plaintext: str,
    sp_cert_pem: bytes,
    *,
    p_saml: str = "saml",
    p_xenc: str = "xenc",
    p_ds: str = "ds",
    wrapper_declares: bool = True,
    inner_declares: bool = True,
) -> str:
    wrapper_ns = f' xmlns:{p_saml}="{NS_ASSERTION}"' if wrapper_declares else ""
    inner = encrypted_data_xml(
        assertion_plaintext,
        sp_cert_pem,
        p_xenc=p_xenc,
        p_ds=p_ds,
        declarations=inner_declares,
    )
    return (
        f"<{p_saml}:EncryptedAssertion{wrapper_ns}>{inner}</{p_saml}:EncryptedAssertion>"
    )


def encrypted_assertion_retrieval_xml(
    assertion_plaintext: str,
    sp_cert_pem: bytes,
    key_id: str = "ek-rev24",
) -> tuple[str, str]:
    """EncryptedAssertion whose EncryptedData names an EncryptedKey by
    RetrievalMethod; the EncryptedKey travels as a sibling of the wrapper."""
    public_key = x509.load_pem_x509_certificate(sp_cert_pem).public_key()
    key = os.urandom(32)
    iv = os.urandom(16)
    raw = assertion_plaintext.encode("utf-8")
    pad_len = 16 - (len(raw) % 16)
    padded = raw + bytes([pad_len]) * pad_len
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
    encrypted_assertion = (
        f'<saml:EncryptedAssertion xmlns:saml="{NS_ASSERTION}">'
        f'<xenc:EncryptedData xmlns:xenc="{NS_XENC}" xmlns:ds="{NS_DSIG}" '
        'Type="http://www.w3.org/2001/04/xmlenc#Element">'
        '<xenc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/>'
        "<ds:KeyInfo>"
        f'<ds:RetrievalMethod URI="#{key_id}" Type="http://www.w3.org/2001/04/xmlenc#EncryptedKey"/>'
        "</ds:KeyInfo>"
        f"<xenc:CipherData><xenc:CipherValue>{data_b64}</xenc:CipherValue></xenc:CipherData>"
        "</xenc:EncryptedData>"
        "</saml:EncryptedAssertion>"
    )
    encrypted_key = (
        f'<xenc:EncryptedKey xmlns:xenc="{NS_XENC}" Id="{key_id}">'
        '<xenc:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#rsa-oaep-mgf1p"/>'
        f"<xenc:CipherData><xenc:CipherValue>{key_b64}</xenc:CipherValue></xenc:CipherData>"
        "</xenc:EncryptedKey>"
    )
    return encrypted_assertion, encrypted_key


def response_xml(
    response_id: str,
    body: str,
    *,
    p_protocol: str = "samlp",
    p_saml: str = "saml",
    p_ds: str = "ds",
    p_xenc: str = "xenc",
    in_response_to: str = "_req-valid-1",
    extensions: str = "",
    root_extra_ns: str = "",
) -> str:
    return (
        f'<{p_protocol}:Response xmlns:{p_protocol}="{NS_PROTOCOL}" xmlns:{p_saml}="{NS_ASSERTION}" '
        f'xmlns:{p_ds}="{NS_DSIG}" xmlns:{p_xenc}="{NS_XENC}"{root_extra_ns} '
        f'ID="{response_id}" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" '
        f'Destination="{SP_ACS}" InResponseTo="{in_response_to}">'
        f"<{p_saml}:Issuer>{IDP_ENTITY}</{p_saml}:Issuer>"
        f"{extensions}"
        f"<{p_protocol}:Status><{p_protocol}:StatusCode Value=\"{STATUS_SUCCESS}\"/></{p_protocol}:Status>"
        f"{body}"
        f"</{p_protocol}:Response>"
    )


def logout_request_xml(
    request_id: str,
    subject: str,
    *,
    p_protocol: str = "samlp",
    p_saml: str = "saml",
    p_ds: str = "ds",
    p_xenc: str = "xenc",
    extensions: str = "",
) -> str:
    return (
        f'<{p_protocol}:LogoutRequest xmlns:{p_protocol}="{NS_PROTOCOL}" xmlns:{p_saml}="{NS_ASSERTION}" '
        f'xmlns:{p_ds}="{NS_DSIG}" xmlns:{p_xenc}="{NS_XENC}" '
        f'ID="{request_id}" Version="2.0" IssueInstant="2026-01-15T11:59:30Z" Destination="{SP_SLO}">'
        f"<{p_saml}:Issuer>{IDP_ENTITY}</{p_saml}:Issuer>"
        f"{extensions}"
        f"{subject}"
        f"<{p_protocol}:SessionIndex>_sess-rev24-1</{p_protocol}:SessionIndex>"
        f"</{p_protocol}:LogoutRequest>"
    )


def make_attack(
    *,
    p_protocol: str = "samlp",
    p_saml: str = "saml",
    p_ds: str = "ds",
    p_xenc: str = "xenc",
    root_extra_ns: str = "",
) -> str:
    """The rev14 finding 1 attack: a decoy EncryptedData in Extensions whose
    plaintext closes Extensions, opens a dummy Assertion and <![CDATA[ swallowing
    the rest of the response, closed by a legal <!--]]>--> inside a plaintext
    RSA-SHA256 assertion.  The real EncryptedAssertion hides an RSA-SHA1-signed
    assertion and is signed by an ECDSA response."""
    rsa_key = serialization.load_pem_private_key(read("idp_key.pem"), password=None)
    rsa_cert = read("idp_cert.pem")
    ec_key = serialization.load_pem_private_key(read("idp_ecdsa_key.pem"), password=None)
    ec_cert = read("idp_ecdsa_cert.pem")
    sp_cert = read("sp_cert.pem")

    weak_assertion = sign_assertion(
        assertion_xml("_assert-rev24-weak", p_saml=p_saml, session_index="_sess-rev24-weak"),
        "_assert-rev24-weak",
        rsa_signer(rsa_key, rsa_cert, sha1=True, p_ds=p_ds),
    )
    encrypted_weak = encrypted_assertion_xml(
        weak_assertion,
        sp_cert,
        p_saml=p_saml,
        p_xenc=p_xenc,
        p_ds=p_ds,
        wrapper_declares=True,
        inner_declares=True,
    )
    strong_assertion = sign_assertion(
        assertion_xml(
            "_assert-rev24-strong",
            p_saml=p_saml,
            session_index="_sess-rev24-strong",
            tail_comment="<!--]]>-->",
        ),
        "_assert-rev24-strong",
        rsa_signer(rsa_key, rsa_cert, sha1=False, p_ds=p_ds),
    )
    decoy_plaintext = (
        f"</{p_protocol}:Extensions>"
        f'<{p_saml}:Assertion ID="_decoy" Version="2.0" IssueInstant="2026-01-15T11:59:30Z">'
        f"<{p_saml}:Issuer>{IDP_ENTITY}</{p_saml}:Issuer>"
        f"<![CDATA["
    )
    decoy = encrypted_data_xml(
        decoy_plaintext,
        sp_cert,
        p_xenc=p_xenc,
        p_ds=p_ds,
        declarations=True,
    )
    raw = response_xml(
        "_resp-rev24-attack",
        body=f"{encrypted_weak}{strong_assertion}",
        p_protocol=p_protocol,
        p_saml=p_saml,
        p_ds=p_ds,
        p_xenc=p_xenc,
        extensions=f"<{p_protocol}:Extensions>{decoy}</{p_protocol}:Extensions>",
        root_extra_ns=root_extra_ns,
    )
    return sign_root(raw, "_resp-rev24-attack", ecdsa_signer(ec_key, ec_cert, p_ds=p_ds))


def normal_encrypted(
    response_id: str,
    assertion_id: str,
    *,
    outer_signer,
    inner_signer,
    p_protocol: str = "samlp",
    p_saml: str = "saml",
    p_ds: str = "ds",
    p_xenc: str = "xenc",
    wrapper_declares: bool = True,
    inner_declares: bool = True,
    root_extra_ns: str = "",
    in_response_to: str = "_req-valid-1",
) -> str:
    sp_cert = read("sp_cert.pem")
    assertion = sign_assertion(
        assertion_xml(assertion_id, p_saml=p_saml, in_response_to=in_response_to),
        assertion_id,
        inner_signer,
    )
    encrypted = encrypted_assertion_xml(
        assertion,
        sp_cert,
        p_saml=p_saml,
        p_xenc=p_xenc,
        p_ds=p_ds,
        wrapper_declares=wrapper_declares,
        inner_declares=inner_declares,
    )
    raw = response_xml(
        response_id,
        body=encrypted,
        p_protocol=p_protocol,
        p_saml=p_saml,
        p_ds=p_ds,
        p_xenc=p_xenc,
        root_extra_ns=root_extra_ns,
        in_response_to=in_response_to,
    )
    return sign_root(raw, response_id, outer_signer)


def main() -> None:
    rsa_key = serialization.load_pem_private_key(read("idp_key.pem"), password=None)
    rsa_cert = read("idp_cert.pem")
    ec_key = serialization.load_pem_private_key(read("idp_ecdsa_key.pem"), password=None)
    ec_cert = read("idp_ecdsa_cert.pem")
    sp_cert = read("sp_cert.pem")
    rsa256 = rsa_signer(rsa_key, rsa_cert, sha1=False)
    rsa1 = rsa_signer(rsa_key, rsa_cert, sha1=True)
    ecdsa256 = ecdsa_signer(ec_key, ec_cert)
    rsa256_s = rsa_signer(rsa_key, rsa_cert, sha1=False, p_ds="s")
    ecdsa256_s = ecdsa_signer(ec_key, ec_cert, p_ds="s")

    # 1. The review's decoy + CDATA/comment attack, in the normal prefixes.
    write("rev24_attack_decoy_cdata_sha1.xml", make_attack())

    # 1b. Same attack with other namespace prefixes.
    write(
        "rev24_prefixes_attack_decoy_sha1.xml",
        make_attack(
            p_protocol="rp",
            p_saml="as",
            p_ds="sg",
            p_xenc="xe",
            root_extra_ns=f' xmlns:unused="{NS_PROTOCOL}"',
        ),
    )

    # 2. Two encrypted parts at the root.
    strong = sign_assertion(
        assertion_xml("_assert-rev24-a", session_index="_sess-rev24-a"),
        "_assert-rev24-a",
        rsa256,
    )
    weak = sign_assertion(
        assertion_xml("_assert-rev24-b", session_index="_sess-rev24-b"),
        "_assert-rev24-b",
        rsa1,
    )
    two = response_xml(
        "_resp-rev24-two",
        body=(
            encrypted_assertion_xml(strong, sp_cert)
            + encrypted_assertion_xml(weak, sp_cert)
        ),
    )
    write(
        "rev24_two_encrypted_parts.xml",
        sign_root(two, "_resp-rev24-two", ecdsa256),
    )

    # 2b. Two EncryptedData inside one EncryptedAssertion wrapper.
    inner_twice = (
        encrypted_data_xml(strong, sp_cert)
        + encrypted_data_xml(weak, sp_cert)
    )
    wrapper_twice = (
        f'<saml:EncryptedAssertion xmlns:saml="{NS_ASSERTION}">{inner_twice}</saml:EncryptedAssertion>'
    )
    raw = response_xml("_resp-rev24-twice", body=wrapper_twice)
    write(
        "rev24_two_enc_data_one_wrapper.xml",
        sign_root(raw, "_resp-rev24-twice", ecdsa256),
    )

    # 3. A lone decoy encrypted part in Extensions; no EncryptedAssertion.
    decoy = encrypted_data_xml("<note>decoy</note>", sp_cert)
    plain = sign_assertion(
        assertion_xml("_assert-rev24-plain"),
        "_assert-rev24-plain",
        rsa256,
    )
    raw = response_xml(
        "_resp-rev24-decoy-only",
        body=plain,
        extensions=f"<samlp:Extensions>{decoy}</samlp:Extensions>",
    )
    write(
        "rev24_decoy_in_extensions_only.xml",
        sign_root(raw, "_resp-rev24-decoy-only", ecdsa256),
    )

    # 4. Encrypted plaintext with a comment after the Assertion (not "exactly
    # one Assertion element and nothing else").
    plain_comment = sign_assertion(
        assertion_xml("_assert-rev24-comment"),
        "_assert-rev24-comment",
        rsa256,
    ) + "<!--trailing-->"
    raw = response_xml(
        "_resp-rev24-comment",
        body=encrypted_assertion_xml(plain_comment, sp_cert),
    )
    write(
        "rev24_encrypted_comment_plaintext.xml",
        sign_root(raw, "_resp-rev24-comment", rsa256),
    )

    # 5. Unclosed tag in the decrypted plaintext.
    unclosed = ('<saml:Assertion xmlns:saml="%s" ID="_assert-rev24-unclosed" Version="2.0" IssueInstant="2026-01-15T11:59:30Z">'
                "<saml:Issuer>%s</saml:Issuer>" % (NS_ASSERTION, IDP_ENTITY))
    raw = response_xml(
        "_resp-rev24-unclosed-plain",
        body=encrypted_assertion_xml(unclosed, sp_cert),
    )
    write(
        "rev24_unclosed_decrypted_assertion.xml",
        sign_root(raw, "_resp-rev24-unclosed-plain", rsa256),
    )

    # 5b. Unclosed tag in the outer document.
    write(
        "rev24_unclosed_outer.xml",
        '<samlp:Response xmlns:samlp="urn:oasis:names:tc:SAML:2.0:protocol" '
        'xmlns:saml="urn:oasis:names:tc:SAML:2.0:assertion" ID="_resp-unclosed" Version="2.0">'
        '<saml:EncryptedAssertion><xenc:EncryptedData '
        'xmlns:xenc="http://www.w3.org/2001/04/xmlenc#">',
    )

    # 6. Normal encrypted RSA and ECDSA answers, normal prefixes.
    write(
        "rev24_enc_rsa_outer_rsa_inner.xml",
        normal_encrypted(
            "_resp-rev24-rsa-rsa",
            "_assert-rev24-rsa-rsa",
            outer_signer=rsa256,
            inner_signer=rsa256,
        ),
    )
    write(
        "rev24_enc_ecdsa_outer_rsa_inner.xml",
        normal_encrypted(
            "_resp-rev24-ec-rsa",
            "_assert-rev24-ec-rsa",
            outer_signer=ecdsa256,
            inner_signer=rsa256,
        ),
    )
    write(
        "rev24_enc_ecdsa_outer_ecdsa_inner.xml",
        normal_encrypted(
            "_resp-rev24-ec-ec",
            "_assert-rev24-ec-ec",
            outer_signer=ecdsa256,
            inner_signer=ecdsa256,
        ),
    )

    # 7. Normal encrypted answers with other namespace prefixes.
    write(
        "rev24_prefixes_encrypted_rsa.xml",
        normal_encrypted(
            "_resp-rev24-prefix-rsa",
            "_assert-rev24-prefix-rsa",
            outer_signer=rsa256_s,
            inner_signer=rsa256_s,
            p_protocol="p",
            p_saml="a",
            p_ds="s",
            p_xenc="e",
            wrapper_declares=True,
            inner_declares=True,
        ),
    )
    write(
        "rev24_prefixes_encrypted_ecdsa.xml",
        normal_encrypted(
            "_resp-rev24-prefix-ecdsa",
            "_assert-rev24-prefix-ecdsa",
            outer_signer=ecdsa256_s,
            inner_signer=rsa256_s,
            p_protocol="p",
            p_saml="a",
            p_ds="s",
            p_xenc="e",
            wrapper_declares=False,
            inner_declares=False,
        ),
    )

    # 8. Normal encrypted ECDSA answer that relies on namespaces declared on
    # Response (wrapper and EncryptedData declare none).
    write(
        "rev24_enc_inherited_namespaces_ecdsa.xml",
        normal_encrypted(
            "_resp-rev24-inherit",
            "_assert-rev24-inherit",
            outer_signer=ecdsa256,
            inner_signer=rsa256,
            wrapper_declares=False,
            inner_declares=False,
        ),
    )

    # 8b. Normal encrypted answer whose EncryptedKey is a Response-level
    # sibling named by RetrievalMethod.
    retrieval_assertion = sign_assertion(
        assertion_xml("_assert-rev24-retrieval"),
        "_assert-rev24-retrieval",
        rsa256,
    )
    encrypted_wrapper, retrieval_key = encrypted_assertion_retrieval_xml(
        retrieval_assertion, sp_cert
    )
    raw = response_xml(
        "_resp-rev24-retrieval",
        body=encrypted_wrapper + retrieval_key,
    )
    write(
        "rev24_enc_retrieval_key_ecdsa.xml",
        sign_root(raw, "_resp-rev24-retrieval", ecdsa256),
    )

    # 9. Logout messages: decoy in Extensions refused, normal EncryptedID
    # accepted, two encrypted parts refused.
    name_id = f'<saml:NameID Format="{NAMEID_EMAIL}">alice@example.test</saml:NameID>'
    decoy_logout = encrypted_data_xml("<note>decoy</note>", sp_cert)
    raw = logout_request_xml(
        "_logout-rev24-decoy",
        name_id,
        extensions=f"<samlp:Extensions>{decoy_logout}</samlp:Extensions>",
    )
    write(
        "rev24_logout_decoy_in_extensions.xml",
        sign_root(raw, "_logout-rev24-decoy", rsa256),
    )
    enc_name_id = encrypted_data_xml(
        f'<saml:NameID xmlns:saml="{NS_ASSERTION}" Format="{NAMEID_EMAIL}">alice@example.test</saml:NameID>',
        sp_cert,
    )
    enc_id = f'<saml:EncryptedID xmlns:saml="{NS_ASSERTION}">{enc_name_id}</saml:EncryptedID>'
    raw = logout_request_xml("_logout-rev24-enc", enc_id)
    write(
        "rev24_logout_encrypted_id.xml",
        sign_root(raw, "_logout-rev24-enc", rsa256),
    )
    raw = logout_request_xml(
        "_logout-rev24-two",
        enc_id,
        extensions=f"<samlp:Extensions>{decoy_logout}</samlp:Extensions>",
    )
    write(
        "rev24_logout_two_encrypted.xml",
        sign_root(raw, "_logout-rev24-two", rsa256),
    )

    print("written rev24 test data")


if __name__ == "__main__":
    main()
