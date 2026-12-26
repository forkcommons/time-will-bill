-- Who may be told about an event on the live screens (JSON); NULL: everybody who may use the area.
ALTER TABLE core_events ADD COLUMN audience TEXT;
