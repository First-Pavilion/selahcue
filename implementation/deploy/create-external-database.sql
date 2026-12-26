-- Creates the SelahCue production role and database on an external PostgreSQL server.
-- It changes no other role or database. Run it as a file from implementation/,
-- never pasted into a prompt:
--
--   PGSSLMODE=require PGCHANNELBINDING=require psql -X -v ON_ERROR_STOP=1 \
--     -h HOST -p PORT -U ADMIN -d postgres -f deploy/create-external-database.sql
--
-- It stops at the first error, for example when the role or database already exists.
-- deploy/README.md, "External PostgreSQL", has the full procedure.
\set ON_ERROR_STOP on
-- This session only: the application's connection settings need a SCRAM password.
SET password_encryption = 'scram-sha-256';
CREATE ROLE selahcue_prod LOGIN;
\echo Choose the password for the new selahcue_prod role:
\password selahcue_prod
CREATE DATABASE selahcue_prod ENCODING 'UTF8' TEMPLATE template0;
REVOKE ALL ON DATABASE selahcue_prod FROM PUBLIC;
GRANT CONNECT, TEMPORARY ON DATABASE selahcue_prod TO selahcue_prod;
\connect selahcue_prod
GRANT USAGE, CREATE ON SCHEMA public TO selahcue_prod;
\echo Done: role and database selahcue_prod are ready.
