SELECT count(*) AS active_account_count
FROM active_accounts
WHERE organization_id = :organization_id;
