-- An analytical warehouse.
CREATE TABLE events (
    id BIGINT PRIMARY KEY,
    kind VARCHAR NOT NULL,
    occurred_at TIMESTAMP NOT NULL
);

CREATE VIEW event_kinds AS SELECT kind, count(*) AS events FROM events GROUP BY kind;
