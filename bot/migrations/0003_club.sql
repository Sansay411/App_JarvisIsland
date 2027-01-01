-- People the bot let into the closed chat of subscribers. Only they are asked
-- to leave when the paid time is over: whom the author added stays.
CREATE TABLE club_members (user_id INTEGER PRIMARY KEY, at INTEGER NOT NULL) STRICT;
-- Who asked to be told when the subscription can be bought again.
CREATE TABLE pro_wait (user_id INTEGER PRIMARY KEY, at INTEGER NOT NULL) STRICT;
