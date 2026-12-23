-- Sincronización opcional con los bancos (ADR 0009). Aquí no hay ninguna clave:
-- la clave privada vive en un fichero aparte, para que copiar la base de datos
-- no copie también la llave que da acceso a los bancos.

-- Una autorización concedida por el usuario en la web de su banco.
CREATE TABLE bank_connections (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    bank_name   TEXT    NOT NULL,
    country     TEXT    NOT NULL,
    session_id  TEXT    NOT NULL,
    valid_until TEXT    NOT NULL,
    -- El banco puede cortar el acceso antes de la fecha prevista.
    ended       INTEGER NOT NULL DEFAULT 0,
    created_at  TEXT    NOT NULL
);

-- Cada cuenta que abre esa autorización y la cuenta de la app a la que va.
CREATE TABLE bank_links (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    connection_id   INTEGER NOT NULL REFERENCES bank_connections (id) ON DELETE CASCADE,
    -- Cambia con cada autorización; `remote_hash` es lo que permanece.
    remote_uid      TEXT    NOT NULL,
    remote_hash     TEXT    NOT NULL UNIQUE,
    label           TEXT    NOT NULL,
    currency        TEXT    NOT NULL,
    account_id      INTEGER UNIQUE REFERENCES accounts (id) ON DELETE SET NULL,
    -- Nada se descarga solo hasta que el usuario acepta la primera descarga.
    confirmed       INTEGER NOT NULL DEFAULT 0,
    synced_through  TEXT,
    last_success_at TEXT,
    last_attempt_at TEXT,
    last_error      TEXT
);

-- Qué movimiento de la app corresponde a cada apunte del banco. Con el
-- movimiento a NULL (el usuario lo borró) el apunte sigue siendo conocido, así
-- que no reaparece en la siguiente sincronización.
CREATE TABLE bank_entries (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id     INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    entry_key      TEXT    NOT NULL,
    transaction_id INTEGER REFERENCES transactions (id) ON DELETE SET NULL,
    UNIQUE (account_id, entry_key)
);

CREATE INDEX idx_bank_entries_transaction ON bank_entries (transaction_id);
