-- The tables of version 14 as players have them, for the upgrade tests: never changed.
CREATE TABLE account (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password TEXT NOT NULL,
    -- net::Role's number: 0 banned, 1 player, 2 verified, 3 moderator, 4 game master.
    role INTEGER NOT NULL DEFAULT 1
);
-- Website logins and game tickets, kept by their tokens' SHA-256.
CREATE TABLE session (
    digest TEXT PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account(id),
    expires INTEGER NOT NULL
);
CREATE TABLE ticket (
    digest TEXT PRIMARY KEY,
    account INTEGER NOT NULL REFERENCES account(id),
    expires INTEGER NOT NULL
);
CREATE TABLE hero (
    name TEXT PRIMARY KEY COLLATE NOCASE,
    account INTEGER NOT NULL REFERENCES account(id),
    profession INTEGER NOT NULL,
    -- rules::hero::Look's body: 1 small and 2 big woman, 3 small and 4 big man.
    body INTEGER NOT NULL DEFAULT 3,
    -- Client playerface ID; 0 means default for body (201 woman, 1 man).
    face INTEGER NOT NULL DEFAULT 0,
    -- Hair style (color * 100 + style); 0 means rules::hero::HAIR (321).
    hair INTEGER NOT NULL DEFAULT 0,
    spouse TEXT NOT NULL DEFAULT '',
    level INTEGER NOT NULL,
    exp INTEGER NOT NULL,
    map TEXT NOT NULL,
    x INTEGER NOT NULL,
    y INTEGER NOT NULL,
    hp INTEGER NOT NULL,
    mp INTEGER NOT NULL,
    silver INTEGER NOT NULL DEFAULT 0,
    donated INTEGER NOT NULL DEFAULT 0,
    -- The day it last sent its free flower or kiss, counted as `present.day` is.
    gift_day INTEGER NOT NULL DEFAULT 0,
    died_at INTEGER NOT NULL DEFAULT 0,
    shackled_until INTEGER NOT NULL DEFAULT 0,
    protected_until INTEGER NOT NULL DEFAULT 0,
    pk_points INTEGER NOT NULL DEFAULT 0,
    -- net::PkMode's number: 0 PK, 1 peace, 2 team, 3 capture.
    pk_mode INTEGER NOT NULL DEFAULT 3,
    -- The skills it knows: magic type:level, comma separated.
    skills TEXT NOT NULL DEFAULT '',
    -- What it holds of the passive tree: node key:rank, comma separated.
    tree TEXT NOT NULL DEFAULT '',
    -- Whether it wears the alternate set: worn slots past net::WORN_SLOTS.
    alt_on INTEGER NOT NULL DEFAULT 0,
    -- Its subclasses: key:level, comma separated.
    subclasses TEXT NOT NULL DEFAULT '',
    bank BLOB,
    last_booth BLOB,
    study INTEGER NOT NULL DEFAULT 0,
    -- Which of the hero select screen's platforms it stands on, from the left.
    platform INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE item (
    hero TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
    worn INTEGER NOT NULL,
    slot INTEGER NOT NULL,
    type INTEGER NOT NULL,
    amount INTEGER NOT NULL,
    bless INTEGER NOT NULL DEFAULT 0,
    col INTEGER NOT NULL DEFAULT 0,
    row INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (hero, worn, slot)
);
CREATE INDEX hero_account ON hero(account);
CREATE TABLE game_status (
    id INTEGER PRIMARY KEY CHECK(id=1),
    online INTEGER NOT NULL,
    updated INTEGER NOT NULL
);
CREATE TABLE broadcast (
    id INTEGER PRIMARY KEY,
    position INTEGER NOT NULL,
    sender TEXT NOT NULL,
    body TEXT NOT NULL,
    addition INTEGER NOT NULL DEFAULT 0
);
-- Flowers and gifts given: data::Present's key, and the day in Istanbul since 1970.
CREATE TABLE present (
    receiver TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
    sender TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
    kind TEXT NOT NULL,
    day INTEGER NOT NULL,
    amount INTEGER NOT NULL,
    PRIMARY KEY (receiver, sender, kind, day)
);
CREATE INDEX present_day ON present(day);
CREATE TABLE arena (
    hero TEXT NOT NULL REFERENCES hero (name) COLLATE NOCASE,
    -- net::ArenaMode's number: 0 solo, 1 team.
    mode INTEGER NOT NULL,
    points INTEGER NOT NULL,
    wins INTEGER NOT NULL,
    losses INTEGER NOT NULL,
    honor INTEGER NOT NULL,
    -- The day, since 1970, that today's numbers are of.
    day INTEGER NOT NULL,
    today_wins INTEGER NOT NULL,
    today_fights INTEGER NOT NULL,
    -- How it stood when the day before ended; rank 0 if it didn't fight then.
    last_rank INTEGER NOT NULL,
    last_points INTEGER NOT NULL,
    last_wins INTEGER NOT NULL,
    last_losses INTEGER NOT NULL,
    PRIMARY KEY (hero, mode)
);
