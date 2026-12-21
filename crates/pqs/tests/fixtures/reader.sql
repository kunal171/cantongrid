-- Install only in the disposable CI PostgreSQL container. No Canton/PQS service is modified.
CREATE ROLE cantongrid_pqs_fixture_reader LOGIN PASSWORD 'local-pqs-fixture-only'
  NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS;
CREATE DATABASE cantongrid_pqs_fixture;
REVOKE ALL ON DATABASE cantongrid_pqs_fixture FROM PUBLIC;
GRANT CONNECT ON DATABASE cantongrid_pqs_fixture TO cantongrid_pqs_fixture_reader;
\connect cantongrid_pqs_fixture

CREATE TABLE public.flyway_schema_history (
  installed_rank integer NOT NULL,
  version text NOT NULL,
  success boolean NOT NULL
);
INSERT INTO public.flyway_schema_history VALUES (1, '041', true), (2, '042', false);

CREATE TABLE public.fixture_creates (
  created_at_offset bigint NOT NULL,
  create_event_pk bigint NOT NULL,
  create_event_id text NOT NULL,
  contract_id text NOT NULL,
  template_fqn text NOT NULL,
  creation_package_id text NOT NULL DEFAULT repeat('a', 64),
  witnesses text[] NOT NULL,
  payload jsonb NOT NULL DEFAULT '{"sequence":"9007199254740993"}',
  created_effective_at timestamptz NOT NULL DEFAULT '2026-01-01 00:00:00+00',
  payload_type text NOT NULL DEFAULT 'template',
  divulged_only boolean NOT NULL DEFAULT false
);
CREATE TABLE public.fixture_archives (
  archived_at_offset bigint NOT NULL,
  archive_event_pk bigint NOT NULL,
  archive_event_id text NOT NULL,
  contract_id text NOT NULL,
  template_fqn text NOT NULL,
  creation_package_id text NOT NULL DEFAULT repeat('a', 64),
  witnesses text[] NOT NULL,
  archived_effective_at timestamptz NOT NULL DEFAULT '2026-01-01 00:00:00+00',
  payload_type text NOT NULL DEFAULT 'template',
  divulged_only boolean NOT NULL DEFAULT false
);

INSERT INTO public.fixture_creates
  (created_at_offset, create_event_pk, create_event_id, contract_id, template_fqn, witnesses)
VALUES
  (2, 1, 'create-old', 'old', 'Fixture:Demo:T', ARRAY['A']),
  (3, 2, 'create-second', 'second', 'Fixture:Demo:T', ARRAY['A', 'B']),
  (4, 3, 'create-hidden', 'hidden', 'Fixture:Demo:T', ARRAY['B']),
  (5, 4, 'create-other', 'other', 'Fixture:Wrong:T', ARRAY['A']),
  (12, 10, 'create-tie-a', 'tie-a', 'Fixture:Demo:T', ARRAY['A']),
  (12, 11, 'create-tie-b', 'tie-b', 'Fixture:Demo:T', ARRAY['A']),
  (12, 12, 'create-tie-hidden', 'tie-hidden', 'Fixture:Demo:T', ARRAY['B']),
  (13, 13, 'create-big', 'big', 'Fixture:Demo:Oversized', ARRAY['A']),
  (3, 14, 'create-unsafe', 'unsafe', 'Fixture:Demo:UnsafeArchive', ARRAY['A']);

UPDATE public.fixture_creates
SET payload = jsonb_build_object('data', repeat('x', 65537))
WHERE contract_id = 'big';

INSERT INTO public.fixture_archives
  (archived_at_offset, archive_event_pk, archive_event_id, contract_id, template_fqn, witnesses)
VALUES
  (15, 20, 'archive-old', 'old', 'Fixture:Demo:T', ARRAY[]::text[]),
  (15, 21, 'archive-hidden', 'hidden', 'Fixture:Demo:T', ARRAY[]::text[]),
  (16, 22, 'archive-unsafe', 'unsafe', 'Fixture:Demo:UnsafeArchive', ARRAY['A']);

CREATE FUNCTION public.oldest_offset() RETURNS bigint
LANGUAGE sql STABLE AS $$ SELECT 1::bigint $$;
CREATE FUNCTION public.latest_offset() RETURNS bigint
LANGUAGE sql STABLE AS $$ SELECT 20::bigint $$;
CREATE FUNCTION public.pruned_offset() RETURNS bigint
LANGUAGE sql STABLE AS $$ SELECT NULL::bigint $$;

-- These functions model only the columns and inclusive ranges the reader consumes.
CREATE FUNCTION public.active(text, bigint) RETURNS SETOF public.fixture_creates
LANGUAGE sql STABLE AS $$
  SELECT c.* FROM public.fixture_creates c
  WHERE c.created_at_offset <= $2 AND NOT EXISTS (
    SELECT 1 FROM public.fixture_archives a
    WHERE a.contract_id = c.contract_id AND a.archived_at_offset <= $2
  )
$$;
CREATE FUNCTION public.creates(text, bigint, bigint) RETURNS SETOF public.fixture_creates
LANGUAGE sql STABLE AS $$
  SELECT * FROM public.fixture_creates WHERE created_at_offset BETWEEN $2 AND $3
$$;
CREATE FUNCTION public.archives(text, bigint, bigint) RETURNS SETOF public.fixture_archives
LANGUAGE sql STABLE AS $$
  SELECT * FROM public.fixture_archives WHERE archived_at_offset BETWEEN $2 AND $3
$$;

GRANT USAGE ON SCHEMA public TO cantongrid_pqs_fixture_reader;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO cantongrid_pqs_fixture_reader;
