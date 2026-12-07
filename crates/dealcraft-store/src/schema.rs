//! Schema v1. Never edit this after release: changes are new steps in
//! `migrate::MIGRATIONS`.

pub(crate) const SCHEMA_V1: &str = r#"
CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE owners (
    handle  TEXT PRIMARY KEY,
    display TEXT NOT NULL,
    active  INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1)),
    rr_last TEXT
);

CREATE TABLE organizations (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    domain     TEXT,
    phone      TEXT,
    owner      TEXT REFERENCES owners(handle),
    notes      TEXT NOT NULL DEFAULT '',
    version    INTEGER NOT NULL DEFAULT 1,
    updated_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX organizations_domain ON organizations(domain) WHERE domain IS NOT NULL;

CREATE TABLE contacts (
    id           INTEGER PRIMARY KEY,
    org_id       INTEGER REFERENCES organizations(id),
    first_name   TEXT NOT NULL CHECK (length(first_name) <= 120),
    last_name    TEXT NOT NULL CHECK (length(last_name) <= 120),
    role         TEXT,
    email        TEXT,
    phone        TEXT,
    owner        TEXT REFERENCES owners(handle),
    source       TEXT NOT NULL DEFAULT '' CHECK (length(source) <= 80),
    lawful_basis TEXT NOT NULL DEFAULT 'legitimate_interest'
                 CHECK (lawful_basis IN ('legitimate_interest', 'consent', 'contract')),
    notes        TEXT NOT NULL DEFAULT '',
    version      INTEGER NOT NULL DEFAULT 1,
    updated_by   TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);
CREATE UNIQUE INDEX contacts_email ON contacts(email) WHERE email IS NOT NULL;
CREATE INDEX contacts_org ON contacts(org_id);

CREATE TABLE pipelines (
    id       INTEGER PRIMARY KEY,
    name     TEXT NOT NULL UNIQUE CHECK (length(name) BETWEEN 1 AND 80),
    position INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE stages (
    id          INTEGER PRIMARY KEY,
    pipeline_id INTEGER NOT NULL REFERENCES pipelines(id),
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    position    INTEGER NOT NULL,
    probability INTEGER NOT NULL CHECK (probability BETWEEN 0 AND 100)
);
CREATE INDEX stages_pipeline ON stages(pipeline_id, position);

CREATE TABLE leads (
    id                INTEGER PRIMARY KEY,
    title             TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    person_name       TEXT,
    org_name          TEXT,
    email             TEXT,
    phone             TEXT,
    source            TEXT NOT NULL DEFAULT '' CHECK (length(source) <= 80),
    lawful_basis      TEXT NOT NULL DEFAULT 'legitimate_interest'
                      CHECK (lawful_basis IN ('legitimate_interest', 'consent', 'contract')),
    status            TEXT NOT NULL DEFAULT 'new'
                      CHECK (status IN ('new', 'qualified', 'disqualified', 'converted')),
    disqualify_reason TEXT,
    owner             TEXT REFERENCES owners(handle),
    converted_deal_id INTEGER REFERENCES deals(id),
    notes             TEXT NOT NULL DEFAULT '',
    version           INTEGER NOT NULL DEFAULT 1,
    updated_by        TEXT NOT NULL,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);

CREATE TABLE deals (
    id               INTEGER PRIMARY KEY,
    title            TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    pipeline_id      INTEGER NOT NULL REFERENCES pipelines(id),
    stage_id         INTEGER NOT NULL REFERENCES stages(id),
    org_id           INTEGER REFERENCES organizations(id),
    contact_id       INTEGER REFERENCES contacts(id),
    value_cents      INTEGER NOT NULL DEFAULT 0 CHECK (value_cents >= 0),
    currency         TEXT NOT NULL DEFAULT 'EUR'
                     CHECK (length(currency) = 3 AND currency = upper(currency)),
    expected_close   TEXT,
    owner            TEXT REFERENCES owners(handle),
    status           TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'won', 'lost')),
    lost_reason      TEXT,
    closed_on        TEXT,
    is_commit        INTEGER NOT NULL DEFAULT 0 CHECK (is_commit IN (0, 1)),
    recurring_months INTEGER CHECK (recurring_months IS NULL OR recurring_months BETWEEN 1 AND 120),
    version          INTEGER NOT NULL DEFAULT 1,
    updated_by       TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    updated_at       TEXT NOT NULL
);
CREATE INDEX deals_stage ON deals(stage_id);
CREATE INDEX deals_owner ON deals(owner, status);

CREATE TABLE deal_stage_history (
    id         INTEGER PRIMARY KEY,
    deal_id    INTEGER NOT NULL REFERENCES deals(id),
    from_stage INTEGER REFERENCES stages(id),
    to_stage   INTEGER NOT NULL REFERENCES stages(id),
    at         TEXT NOT NULL,
    actor      TEXT NOT NULL
);
CREATE INDEX deal_stage_history_deal ON deal_stage_history(deal_id);

CREATE TABLE activities (
    id           INTEGER PRIMARY KEY,
    kind         TEXT NOT NULL CHECK (kind IN ('call', 'meeting', 'task', 'email', 'note')),
    subject      TEXT NOT NULL CHECK (length(subject) BETWEEN 1 AND 200),
    due_date     TEXT,
    due_time     TEXT,
    duration_min INTEGER CHECK (duration_min IS NULL OR duration_min BETWEEN 1 AND 1440),
    done         INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    done_on      TEXT,
    owner        TEXT REFERENCES owners(handle),
    deal_id      INTEGER REFERENCES deals(id),
    contact_id   INTEGER REFERENCES contacts(id),
    org_id       INTEGER REFERENCES organizations(id),
    lead_id      INTEGER REFERENCES leads(id),
    notes        TEXT NOT NULL DEFAULT '',
    version      INTEGER NOT NULL DEFAULT 1,
    updated_by   TEXT NOT NULL,
    created_at   TEXT NOT NULL,
    updated_at   TEXT NOT NULL
);
CREATE INDEX activities_due ON activities(done, due_date);
CREATE INDEX activities_deal ON activities(deal_id);

CREATE TABLE events (
    id        INTEGER PRIMARY KEY,
    at        TEXT NOT NULL,
    actor     TEXT NOT NULL,
    kind      TEXT NOT NULL,
    entity    TEXT NOT NULL,
    entity_id INTEGER,
    payload   TEXT NOT NULL DEFAULT '{}'
);
CREATE INDEX events_entity ON events(entity, entity_id);
"#;

/// Schema v2 (Tier 4): quotes, mail log, bus de-duplication, per-pipeline
/// task hand-over. Applied by `migrate::MIGRATIONS`.
pub(crate) const SCHEMA_V2: &str = r#"
CREATE TABLE quotes (
    id          INTEGER PRIMARY KEY,
    deal_id     INTEGER NOT NULL REFERENCES deals(id),
    number      TEXT NOT NULL,
    revision    INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    status      TEXT NOT NULL DEFAULT 'draft'
                CHECK (status IN ('draft', 'sent', 'accepted', 'rejected', 'superseded')),
    valid_until TEXT,
    discount_bp INTEGER NOT NULL DEFAULT 0 CHECK (discount_bp BETWEEN 0 AND 10000),
    currency    TEXT NOT NULL DEFAULT 'EUR',
    notes       TEXT NOT NULL DEFAULT '',
    sent_on     TEXT,
    decided_on  TEXT,
    version     INTEGER NOT NULL DEFAULT 1,
    updated_by  TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL,
    UNIQUE (number, revision)
);
CREATE INDEX quotes_deal ON quotes(deal_id);

CREATE TABLE quote_lines (
    id          INTEGER PRIMARY KEY,
    quote_id    INTEGER NOT NULL REFERENCES quotes(id),
    position    INTEGER NOT NULL,
    description TEXT NOT NULL CHECK (length(description) BETWEEN 1 AND 500),
    qty_milli   INTEGER NOT NULL CHECK (qty_milli > 0),
    unit_cents  INTEGER NOT NULL CHECK (unit_cents >= 0),
    vat_pct     INTEGER NOT NULL CHECK (vat_pct IN (0, 10, 13, 20))
);
CREATE INDEX quote_lines_quote ON quote_lines(quote_id, position);

CREATE TABLE mail_log (
    id          INTEGER PRIMARY KEY,
    message_id  TEXT NOT NULL UNIQUE,
    direction   TEXT NOT NULL CHECK (direction IN ('in', 'out')),
    at          TEXT NOT NULL,
    from_addr   TEXT NOT NULL,
    to_addrs    TEXT NOT NULL,
    subject     TEXT NOT NULL,
    contact_id  INTEGER REFERENCES contacts(id),
    deal_id     INTEGER REFERENCES deals(id),
    activity_id INTEGER REFERENCES activities(id),
    path        TEXT,
    logged_at   TEXT NOT NULL,
    logged_by   TEXT NOT NULL
);
CREATE INDEX mail_log_contact ON mail_log(contact_id);
CREATE INDEX mail_log_deal ON mail_log(deal_id);

CREATE TABLE bus_seen (
    event_id TEXT PRIMARY KEY,
    kind     TEXT NOT NULL,
    at       TEXT NOT NULL
);

ALTER TABLE pipelines ADD COLUMN send_tasks INTEGER NOT NULL DEFAULT 0 CHECK (send_tasks IN (0, 1));
"#;
