-- Payments for Jarvis Cloud in Telegram Stars. Kept after «erase my data»:
-- without the charge id a payment cannot be given back.
CREATE TABLE payments (
  charge_id TEXT PRIMARY KEY,
  user_id INTEGER NOT NULL,
  stars INTEGER NOT NULL,
  until INTEGER NOT NULL,
  at INTEGER NOT NULL,
  refunded INTEGER NOT NULL DEFAULT 0,
  -- The cloud knows about it. Until then the cron keeps telling it.
  settled INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX payments_user ON payments (user_id, at);
CREATE INDEX payments_waiting ON payments (at) WHERE settled = 0;
