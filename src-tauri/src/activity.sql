CREATE TABLE IF NOT EXISTS activity (
    id TEXT PRIMARY KEY,
    source TEXT NOT NULL,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    stamp INTEGER NOT NULL,
    digest TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS activity_by_time ON activity(stamp DESC);
CREATE INDEX IF NOT EXISTS activity_by_source ON activity(source, stamp DESC);
CREATE TABLE IF NOT EXISTS activity_previews (
    event TEXT PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
    jpeg TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS activity_habits (
    id TEXT PRIMARY KEY,
    text TEXT NOT NULL,
    corrected INTEGER NOT NULL DEFAULT 0,
    updated INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS activity_support (
    habit TEXT REFERENCES activity_habits(id) ON DELETE CASCADE,
    event TEXT REFERENCES activity(id) ON DELETE CASCADE,
    PRIMARY KEY(habit, event)
);
CREATE VIRTUAL TABLE IF NOT EXISTS activity_vectors USING vec0(
    event_id TEXT PRIMARY KEY, space TEXT PARTITION KEY, feature float[192]
);
CREATE TRIGGER IF NOT EXISTS activity_unembed AFTER DELETE ON activity BEGIN
    DELETE FROM activity_vectors WHERE event_id=OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS activity_remove_learning BEFORE DELETE ON activity BEGIN
    DELETE FROM activity_habits WHERE id IN (
        SELECT habit FROM activity_support WHERE event=OLD.id
    );
END;
CREATE TABLE IF NOT EXISTS activity_dirty (day TEXT PRIMARY KEY);
CREATE TRIGGER IF NOT EXISTS activity_dirty_insert AFTER INSERT ON activity BEGIN
    INSERT OR IGNORE INTO activity_dirty VALUES(date(NEW.stamp,'unixepoch'));
END;
CREATE TRIGGER IF NOT EXISTS activity_dirty_delete AFTER DELETE ON activity BEGIN
    INSERT OR IGNORE INTO activity_dirty VALUES(date(OLD.stamp,'unixepoch'));
END;

-- Earlier versions deleted the entire conversation from this trigger.
-- Screen deletion and selective chat reconciliation now share a transaction in Rust.
DROP TRIGGER IF EXISTS activity_forget_chats;

CREATE TABLE IF NOT EXISTS imported_passages (
    id TEXT PRIMARY KEY, title TEXT NOT NULL, body TEXT NOT NULL, kind TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS imported_by_kind ON imported_passages(kind);

CREATE TABLE IF NOT EXISTS prepared_baggage (
    booking TEXT PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
    note TEXT
);

CREATE TABLE IF NOT EXISTS proactive_dismissals (
    digest TEXT PRIMARY KEY,
    expires INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS proactive_feedback (
    app TEXT NOT NULL, kind TEXT NOT NULL, balance INTEGER NOT NULL, updated INTEGER NOT NULL,
    PRIMARY KEY(app,kind)
);


CREATE VIEW IF NOT EXISTS retrieval_passages AS
    SELECT rowid AS search_rowid,id,source,title,body,stamp FROM activity
    UNION ALL SELECT -rowid,id,'import-' || kind,title,body,NULL FROM imported_passages;

CREATE VIRTUAL TABLE IF NOT EXISTS passage_search USING fts5(
    title,body,content='retrieval_passages',content_rowid='search_rowid',tokenize='porter unicode61'
);
CREATE TRIGGER IF NOT EXISTS passage_screen_add AFTER INSERT ON activity BEGIN
    INSERT INTO passage_search(rowid,title,body) VALUES(NEW.rowid,NEW.title,NEW.body);
END;
CREATE TRIGGER IF NOT EXISTS passage_screen_remove AFTER DELETE ON activity BEGIN
    INSERT INTO passage_search(passage_search,rowid,title,body) VALUES('delete',OLD.rowid,OLD.title,OLD.body);
END;
CREATE TRIGGER IF NOT EXISTS passage_import_add AFTER INSERT ON imported_passages BEGIN
    INSERT INTO passage_search(rowid,title,body) VALUES(-NEW.rowid,NEW.title,NEW.body);
END;
CREATE TRIGGER IF NOT EXISTS passage_import_remove AFTER DELETE ON imported_passages BEGIN
    INSERT INTO passage_search(passage_search,rowid,title,body) VALUES('delete',-OLD.rowid,OLD.title,OLD.body);
    DELETE FROM activity_vectors WHERE event_id=OLD.id;
END;
