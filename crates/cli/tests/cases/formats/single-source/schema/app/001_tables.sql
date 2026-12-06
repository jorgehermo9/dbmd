-- Customers, orders, and a reporting view.
CREATE TABLE users (
    id INTEGER PRIMARY KEY,
    email TEXT NOT NULL UNIQUE
);

CREATE TABLE orders (
    id INTEGER PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users (id),
    total_cents INTEGER NOT NULL CHECK (total_cents >= 0)
);

CREATE INDEX orders_by_user ON orders (user_id);

CREATE VIEW order_totals AS
SELECT user_id, sum(total_cents) AS total_cents FROM orders GROUP BY user_id;
