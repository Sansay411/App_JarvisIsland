-- Jarvis Cloud is paid. `id` is the SHA-256 of the access code: the code
-- itself is not kept. `source` says who paid (telegram:<user>, gift:<uuid>).
CREATE TABLE IF NOT EXISTS subs (
  id TEXT PRIMARY KEY,
  source TEXT NOT NULL UNIQUE,
  until INTEGER NOT NULL,
  created_at INTEGER NOT NULL
);
-- Computers of a subscription, the newest ones win.
CREATE TABLE IF NOT EXISTS sub_devices (
  device TEXT PRIMARY KEY,
  sub TEXT NOT NULL,
  at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS sub_devices_sub ON sub_devices (sub, at);
