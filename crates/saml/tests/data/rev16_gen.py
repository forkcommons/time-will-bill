"""Review rev16 test data for crates/saml and crates/areas/sso tests.

Independent signer: cryptography + lxml, fixed clock 2026-01-15T12:00:00Z.
All names, addresses and keys are example.test placeholders.
"""
from __future__ import annotations

from cryptography.hazmat.primitives import serialization

import rev24_gen as g

OTHER = "http://other.example.test"


def main() -> None:
    rsa_key = serialization.load_pem_private_key(g.read("idp_key.pem"), password=None)
    rsa_cert = g.read("idp_cert.pem")
    signer = g.rsa_signer(rsa_key, rsa_cert, sha1=False)

    # A valid signed assertion whose Audience, Recipient and Destination are
    # another receiver, as a request with Host: other.example.test would make
    # the SP expect when app_base_url is empty.
    assertion = g.assertion_xml(
        "_assert-other-1",
        in_response_to="_req-other-1",
        session_index="_sess-other-1",
    )
    assertion = assertion.replace(g.SP_ACS, f"{OTHER}/auth/saml/acs").replace(
        g.SP_ENTITY, f"{OTHER}/auth/saml/metadata"
    )
    signed_assertion = g.sign_assertion(assertion, "_assert-other-1", signer)
    raw = g.response_xml(
        "_resp-other-1",
        signed_assertion,
        in_response_to="_req-other-1",
    )
    raw = raw.replace(g.SP_ACS, f"{OTHER}/auth/saml/acs")
    g.write("response_other_receiver.xml", g.sign_root(raw, "_resp-other-1", signer))
    print("written rev16 test data")


if __name__ == "__main__":
    main()
