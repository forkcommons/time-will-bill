-- An earlier build made a hidden person "portal-client-{id}" for each client of the portal. A client
-- session needs no person now, so nobody may sign in with them. The rows stay for their history.
DELETE FROM core_sessions
WHERE user_id IN (SELECT id FROM users WHERE role = 'client_portal' AND username LIKE 'portal-client-%');

UPDATE users SET is_active = 0
WHERE role = 'client_portal' AND username LIKE 'portal-client-%';
