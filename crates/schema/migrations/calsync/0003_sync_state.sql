-- Sync cursors (Google syncToken, Microsoft Graph delta link, CalDAV token) and the
-- PKCE code verifier of an OAuth sign-in that is waiting for its callback.
ALTER TABLE calendar_integrations ADD COLUMN sync_token TEXT;
ALTER TABLE calendar_oauth_states ADD COLUMN code_verifier TEXT;
