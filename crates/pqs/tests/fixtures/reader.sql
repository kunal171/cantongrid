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

-- Production queries read the event ID's offset and node ID as separate fields.
CREATE TYPE public.fixture_event_id AS ("offset" bigint, node_id integer);

CREATE TABLE public.__transactions (
  ix bigint PRIMARY KEY,
  transaction_id text NOT NULL
);
INSERT INTO public.__transactions VALUES
  (12, 'tree-complete'), (13, 'tree-hidden'), (16, 'exercise-only'),
  (17, 'create-only'), (31, 'alternate-transaction');

CREATE TABLE public.fixture_creates (
  created_at_offset bigint NOT NULL,
  create_event_pk bigint NOT NULL,
  create_event_id public.fixture_event_id NOT NULL,
  created_at_ix bigint,
  redaction_id text,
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
  (2, 1, ROW(2, 1), 'old', 'Fixture:Demo:T', ARRAY['A']),
  (3, 2, ROW(3, 2), 'second', 'Fixture:Demo:T', ARRAY['A', 'B']),
  (4, 3, ROW(4, 3), 'hidden', 'Fixture:Demo:T', ARRAY['B']),
  (5, 4, ROW(5, 4), 'other', 'Fixture:Wrong:T', ARRAY['A']),
  (12, 10, ROW(12, 10), 'tie-a', 'Fixture:Demo:T', ARRAY['A']),
  (12, 11, ROW(12, 11), 'tie-b', 'Fixture:Demo:T', ARRAY['A']),
  (12, 12, ROW(12, 12), 'tie-hidden', 'Fixture:Demo:T', ARRAY['B']),
  (13, 13, ROW(13, 13), 'big', 'Fixture:Demo:Oversized', ARRAY['A']),
  (3, 14, ROW(3, 14), 'unsafe', 'Fixture:Demo:UnsafeArchive', ARRAY['A']);

UPDATE public.fixture_creates
SET payload = jsonb_build_object('data', repeat('x', 65537))
WHERE contract_id = 'big';

INSERT INTO public.fixture_archives
  (archived_at_offset, archive_event_pk, archive_event_id, contract_id, template_fqn, witnesses)
VALUES
  (15, 20, 'archive-old', 'old', 'Fixture:Demo:T', ARRAY[]::text[]),
  (15, 21, 'archive-hidden', 'hidden', 'Fixture:Demo:T', ARRAY[]::text[]),
  (16, 22, 'archive-unsafe', 'unsafe', 'Fixture:Demo:UnsafeArchive', ARRAY['A']);

CREATE TABLE public.fixture_exercises (
  exercised_at_offset bigint NOT NULL,
  exercise_event_id public.fixture_event_id NOT NULL,
  exercised_at_ix bigint NOT NULL,
  contract_id text NOT NULL DEFAULT 'tree-parent',
  template_fqn text NOT NULL,
  package_id text NOT NULL DEFAULT repeat('a', 64),
  choice text NOT NULL DEFAULT 'Split',
  choice_fqn text GENERATED ALWAYS AS (
    CASE WHEN template_fqn = 'Fixture:Demo:IndirectChoice'
      THEN 'Fixture:Demo:Interface:Split'
      ELSE template_fqn || ':' || choice
    END
  ) STORED,
  consuming boolean NOT NULL DEFAULT false,
  argument jsonb NOT NULL DEFAULT '{"amount":"12345678901234567890.0000000001"}',
  result jsonb NOT NULL DEFAULT '{"sequence":"9007199254740993"}',
  controllers text[] NOT NULL DEFAULT ARRAY['A'],
  witnesses text[],
  exercised_effective_at timestamptz NOT NULL DEFAULT '2026-01-01 00:00:00+00',
  last_descendant_node_id integer NOT NULL,
  redaction_id text
);

-- A full tree, a tree with one hidden node, an exercise-only transaction and a standalone create.
INSERT INTO public.fixture_creates
  (created_at_offset, create_event_pk, create_event_id, created_at_ix,
   contract_id, template_fqn, witnesses, divulged_only)
VALUES
  (4, 100, ROW(4, 0), NULL, 'tree-parent', 'Fixture:Demo:Tree', ARRAY['A'], false),
  (12, 101, ROW(12, 1), 12, 'visible-child', 'Fixture:Demo:Tree', ARRAY['A', 'B'], false),
  (12, 102, ROW(12, 2), 12, 'divulged-child', 'Fixture:Demo:Tree', ARRAY['A'], true),
  (13, 103, ROW(13, 2), 13, 'after-hidden', 'Fixture:Demo:Tree', ARRAY['A'], false),
  (17, 104, ROW(17, 0), 17, 'standalone', 'Fixture:Demo:Tree', ARRAY['A'], false),
  (12, 105, ROW(12, 1), 12, 'unknown-creation', 'Fixture:Demo:UnknownCreation', ARRAY[]::text[], false),
  (12, 106, ROW(11, 1), 12, 'wrong-offset', 'Fixture:Demo:WrongCreationOffset', ARRAY['A'], false),
  (12, 107, ROW(12, 1), 12, 'duplicate-witness', 'Fixture:Demo:DuplicateCreationWitness', ARRAY['A', 'A'], false),
  (12, 108, ROW(12, 1), 31, 'mixed-transaction', 'Fixture:Demo:MixedTransaction', ARRAY['A'], false),
  (12, 109, ROW(12, 2), 12, 'crossing-child', 'Fixture:Demo:CrossingBounds', ARRAY['A'], false),
  (12, 110, ROW(12, 3), 12, 'crossing-child2', 'Fixture:Demo:CrossingBounds', ARRAY['A'], false);

INSERT INTO public.fixture_archives
  (archived_at_offset, archive_event_pk, archive_event_id, contract_id, template_fqn, witnesses)
VALUES
  (12, 116, 'archive-parent', 'tree-parent', 'Fixture:Demo:Tree', ARRAY[]::text[]);

INSERT INTO public.fixture_exercises
  (exercised_at_offset, exercise_event_id, exercised_at_ix, template_fqn, witnesses,
   last_descendant_node_id, consuming)
VALUES
  (12, ROW(12, 0), 12, 'Fixture:Demo:Tree', ARRAY['A'], 2, true),
  (13, ROW(13, 0), 13, 'Fixture:Demo:Tree', ARRAY['A'], 2, false),
  (13, ROW(13, 1), 13, 'Fixture:Demo:Tree', ARRAY['B'], 1, false),
  (16, ROW(16, 0), 16, 'Fixture:Demo:Tree', ARRAY['A'], -1, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:UnknownExercise', NULL, 0, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:RedactedExercise', ARRAY['A'], 0, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:IndirectChoice', ARRAY['A'], 0, false),
  (12, ROW(11, 0), 12, 'Fixture:Demo:WrongExerciseOffset', ARRAY['A'], 0, false),
  (12, ROW(12, 0), 99, 'Fixture:Demo:MissingTransaction', ARRAY['A'], 0, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:DuplicateControllers', ARRAY['A'], 0, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:BigArgument', ARRAY['A'], 0, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:BigResult', ARRAY['A'], 0, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:MixedTransaction', ARRAY['A'], 1, false),
  (12, ROW(12, 0), 12, 'Fixture:Demo:CrossingBounds', ARRAY['A'], 2, false),
  (12, ROW(12, 1), 12, 'Fixture:Demo:CrossingBounds', ARRAY['A'], 3, false);

UPDATE public.fixture_exercises SET redaction_id = 'redacted'
  WHERE template_fqn = 'Fixture:Demo:RedactedExercise';
UPDATE public.fixture_exercises SET controllers = ARRAY['A', 'A']
  WHERE template_fqn = 'Fixture:Demo:DuplicateControllers';
UPDATE public.fixture_exercises SET argument = to_jsonb(repeat('x', 65536))
  WHERE template_fqn = 'Fixture:Demo:BigArgument';
UPDATE public.fixture_exercises SET result = to_jsonb(repeat('x', 65536))
  WHERE template_fqn = 'Fixture:Demo:BigResult';

-- The two limits are independent: 65 small nodes, or 18 individually valid 60 KB arguments.
INSERT INTO public.fixture_exercises
  (exercised_at_offset, exercise_event_id, exercised_at_ix, template_fqn,
   witnesses, last_descendant_node_id, argument)
SELECT 12, ROW(12, n)::public.fixture_event_id, 12, 'Fixture:Demo:' || test.template,
       ARRAY['A'], n, to_jsonb(repeat('x', test.argument_bytes))
FROM (VALUES ('ExactNodeBudget', 64, 1), ('NodeBudget', 65, 1), ('ByteBudget', 18, 60000))
  AS test(template, nodes, argument_bytes)
CROSS JOIN LATERAL generate_series(1, test.nodes) AS series(n);

-- Include JSON's two quote bytes in the 65,536-byte field boundary.
UPDATE public.fixture_exercises SET argument = to_jsonb(repeat('x', 65534))
  WHERE template_fqn = 'Fixture:Demo:ExactNodeBudget' AND (exercise_event_id).node_id = 1;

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

CREATE FUNCTION public.exercises(text, bigint, bigint) RETURNS SETOF public.fixture_exercises
LANGUAGE sql STABLE AS $$
  SELECT * FROM public.fixture_exercises WHERE exercised_at_offset BETWEEN $2 AND $3
$$;

GRANT USAGE ON SCHEMA public TO cantongrid_pqs_fixture_reader;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO cantongrid_pqs_fixture_reader;
