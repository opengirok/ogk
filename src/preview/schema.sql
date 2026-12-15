PRAGMA foreign_keys = ON;

-- Local preview projection of the OGK bills schema. Attachments are a related record.
CREATE TABLE IF NOT EXISTS preview_bills (
    user_id TEXT NOT NULL,
    registration_proc_number TEXT NOT NULL,
    dept_sn TEXT NOT NULL,
    registration_number TEXT NOT NULL,
    group_id TEXT,
    request_date TEXT NOT NULL,
    request_subject TEXT NOT NULL,
    row_data TEXT NOT NULL,
    attachment_issue TEXT,
    PRIMARY KEY (user_id, registration_proc_number, dept_sn)
);
CREATE INDEX IF NOT EXISTS preview_bills_period ON preview_bills(user_id, request_date);
CREATE TABLE IF NOT EXISTS preview_attachments (
    id TEXT PRIMARY KEY,
    user_id TEXT NOT NULL,
    registration_proc_number TEXT NOT NULL,
    dept_sn TEXT NOT NULL,
    name TEXT NOT NULL,
    bytes INTEGER NOT NULL CHECK (bytes >= 0),
    FOREIGN KEY (user_id, registration_proc_number, dept_sn)
        REFERENCES preview_bills(user_id, registration_proc_number, dept_sn) ON DELETE CASCADE
);
CREATE TABLE IF NOT EXISTS preview_jobs (
    id TEXT PRIMARY KEY,
    account_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    data TEXT NOT NULL
);
