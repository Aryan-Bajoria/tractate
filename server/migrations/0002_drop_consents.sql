-- The software no longer has terms to accept or marketing email to opt in to.
DROP TABLE consents;
ALTER TABLE users DROP COLUMN marketing_opt_in;
