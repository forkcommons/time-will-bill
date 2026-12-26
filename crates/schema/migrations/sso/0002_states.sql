-- Pending single sign-on attempts (OIDC and SAML), kept between the redirect and the callback.
CREATE TABLE sso_login_states (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL,
    state TEXT NOT NULL UNIQUE,
    nonce TEXT,
    code_verifier TEXT,
    redirect_uri TEXT,
    next_url TEXT,
    pending_json TEXT,
    expires_at TEXT NOT NULL, -- instant
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_sso_login_states_state ON sso_login_states (state);

-- Discovery document and signing keys of the OIDC provider, as last fetched.
CREATE TABLE sso_oidc_cache (
    issuer TEXT PRIMARY KEY,
    metadata TEXT,
    fetched_at TEXT, -- instant
    jwks TEXT,
    jwks_fetched_at TEXT -- instant
) STRICT;

-- One-use SAML response and assertion IDs, to refuse a repeated reply.
CREATE TABLE sso_saml_used (
    key TEXT PRIMARY KEY,
    expires_at TEXT NOT NULL, -- instant
    created_at TEXT NOT NULL -- instant
) STRICT;
