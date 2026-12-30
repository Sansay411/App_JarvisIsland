-- One row per person. The bot keeps a single message in the chat: screen_id.
CREATE TABLE users (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL DEFAULT '',
  username TEXT,
  lang TEXT NOT NULL DEFAULT 'ru',
  os TEXT,
  screen_id INTEGER,
  -- What the next typed message means: '' (a question), 'fb:<kind>', 'thread:<id>', 'reply:<id>', 'cast'.
  mode TEXT NOT NULL DEFAULT '',
  -- Grows with every action, so a late answer never paints over a newer screen.
  rev INTEGER NOT NULL DEFAULT 0,
  subscribed INTEGER NOT NULL DEFAULT 0,
  blocked INTEGER NOT NULL DEFAULT 0,
  -- The last few questions and answers, JSON.
  talk TEXT NOT NULL DEFAULT '[]',
  joined_at INTEGER NOT NULL,
  seen_at INTEGER NOT NULL
) STRICT;
CREATE INDEX users_subscribed ON users (id) WHERE subscribed = 1 AND blocked = 0;
CREATE INDEX users_joined ON users (joined_at);
CREATE INDEX users_seen ON users (seen_at);

CREATE TABLE tickets (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  user_id INTEGER NOT NULL,
  kind TEXT NOT NULL,
  os TEXT,
  status TEXT NOT NULL DEFAULT 'open', -- open, answered, closed
  helped INTEGER,
  -- The person has an answer they have not opened yet.
  unread INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
) STRICT;
CREATE INDEX tickets_user ON tickets (user_id, updated_at);
CREATE INDEX tickets_status ON tickets (status, updated_at);

-- Messages of a ticket; ticket_id is NULL while the person is still writing.
CREATE TABLE posts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ticket_id INTEGER,
  user_id INTEGER NOT NULL,
  owner INTEGER NOT NULL DEFAULT 0,
  text TEXT NOT NULL DEFAULT '',
  file_kind TEXT,
  file_id TEXT,
  at INTEGER NOT NULL
) STRICT;
CREATE INDEX posts_ticket ON posts (ticket_id, id);
CREATE INDEX posts_draft ON posts (user_id, id) WHERE ticket_id IS NULL;

-- Telegram's own ids of the animations, so they are uploaded once.
CREATE TABLE media (name TEXT PRIMARY KEY, file_id TEXT NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE kv (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT, WITHOUT ROWID;

CREATE TABLE usage (
  day TEXT NOT NULL,
  subject TEXT NOT NULL,
  kind TEXT NOT NULL,
  amount INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (day, subject, kind)
) STRICT, WITHOUT ROWID;

-- Mailings go out in small portions from the cron trigger.
CREATE TABLE casts (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL, -- release, text
  body TEXT NOT NULL, -- version or text
  after_id INTEGER NOT NULL DEFAULT 0,
  sent INTEGER NOT NULL DEFAULT 0,
  failed INTEGER NOT NULL DEFAULT 0,
  done INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
) STRICT;
