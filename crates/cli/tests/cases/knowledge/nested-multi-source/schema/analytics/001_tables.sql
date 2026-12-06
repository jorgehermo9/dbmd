-- Daily aggregates derived from orders.
CREATE TABLE daily_revenue (
    day TEXT PRIMARY KEY,
    revenue_cents INTEGER NOT NULL
);
