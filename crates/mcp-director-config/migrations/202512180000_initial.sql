-- Initial migration

CREATE TABLE IF NOT EXISTS backends (
    name TEXT PRIMARY KEY,
    transport TEXT NOT NULL,
    config TEXT NOT NULL, -- JSON representation of ServerConfig
    status TEXT NOT NULL DEFAULT 'unknown',
    last_seen DATETIME
);

CREATE TABLE IF NOT EXISTS tools (
    id TEXT PRIMARY KEY, -- server_name/original_name
    server_name TEXT NOT NULL,
    original_name TEXT NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    input_schema TEXT NOT NULL,
    FOREIGN KEY (server_name) REFERENCES backends(name)
);

CREATE TABLE IF NOT EXISTS request_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    timestamp DATETIME DEFAULT CURRENT_TIMESTAMP,
    method TEXT NOT NULL,
    params TEXT,
    response TEXT,
    duration_ms INTEGER,
    error TEXT
);
