-- Update request_logs table
ALTER TABLE request_logs ADD COLUMN session_id TEXT;
ALTER TABLE request_logs ADD COLUMN profile_name TEXT;
ALTER TABLE request_logs RENAME COLUMN duration_ms TO latency_ms;

CREATE INDEX IF NOT EXISTS idx_request_logs_timestamp ON request_logs(timestamp);
CREATE INDEX IF NOT EXISTS idx_request_logs_method ON request_logs(method);
