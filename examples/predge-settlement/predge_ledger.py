"""LocalNet setup for the Predge stand-in: DAR, five parties, two records and a separate PQS source.

Everything here targets the disposable loopback LocalNet only. Party and contract IDs
are saved to the git-ignored .local/predge directory and never printed.
"""
import json
import subprocess
import sys
import time
from pathlib import Path
from urllib.error import HTTPError, URLError
from zipfile import ZipFile

EXAMPLE = Path(__file__).resolve().parent
ROOT = EXAMPLE.parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
from devtools.common import ENV, pg_command, write_private  # noqa: E402
from devtools.http import open_local  # noqa: E402
from devtools.ledger import get, request, token  # noqa: E402
from devtools.pqs import source_config  # noqa: E402
from devtools.visibility import ensure_user, right  # noqa: E402

DIRECTORY = ROOT / '.local/predge'
DAR = EXAMPLE / '.daml/dist/cantongrid-predge-settlement-example-0.1.0.dar'
BASE = 'http://127.0.0.1:3975'
PACKAGE_NAME = 'cantongrid-predge-settlement-example'
MODULE = 'PredgeSettlement'
ENTITIES = ('SettlementRecord', 'AuditorRecord')
ROLES = ('operator', 'payer', 'provider', 'auditor', 'outsider')
WRITER = 'cantongrid-predge-writer'
SOURCE_USER = 'cantongrid-predge-source'
COMMAND_ID = 'cantongrid-predge-seed-v1'
DATABASE = 'cantongrid_predge'
READER = 'cantongrid_predge_reader'
READER_PASSWORD = 'local-predge-reader'  # Disposable fixture password, like the other local readers.
SOURCE_PORT = 18082
PLACEHOLDERS = {'Operator': 'operator', 'Payer': 'payer', 'Provider': 'provider', 'Auditor': 'auditor'}
PARTY_FIELDS = ('operator', 'payer', 'provider', 'auditor')
CHECKED_FIELDS = ('paymentId', 'amount', 'amountOwed', 'amountRefunded', 'outcome', 'canonical')


def package_id():
    """Read the built DAR's main package ID; never guess a deployed package."""
    with ZipFile(DAR) as archive:
        lines = []
        for line in archive.read('META-INF/MANIFEST.MF').decode().splitlines():
            if line.startswith(' '):
                lines[-1] += line[1:]
            else:
                lines.append(line)
    manifest = dict(line.split(': ', 1) for line in lines if ': ' in line)
    return Path(manifest['Main-Dalf']).stem.rsplit('-', 1)[1]


def template_id(entity):
    """Reference the template by package name, so the ledger resolves the uploaded package."""
    return f'#{PACKAGE_NAME}:{MODULE}:{entity}'


def payload(name):
    """Load one example payload file exactly as committed."""
    return json.loads((EXAMPLE / name).read_text())


def ledger_arguments(example, parties):
    """Return a new payload with placeholder party names replaced; other values stay byte-identical."""
    result = dict(example)
    for field in PARTY_FIELDS:
        if field in result:
            placeholder = result[field]
            if placeholder not in PLACEHOLDERS:
                raise ValueError('Example payload has an unknown party placeholder')
            result[field] = parties[PLACEHOLDERS[placeholder]]
    return result


def upload_dar(admin):
    """Validate then upload the example DAR, only when its package is not already present."""
    pid = package_id()
    if pid in get(BASE, '/v2/packages', admin)['packageIds']:
        return pid
    for path in ('/v2/dars/validate', '/v2/dars?vetAllPackages=true'):
        request(BASE, path, admin, body=DAR.read_bytes(),
                content_type='application/octet-stream', read_json=False, timeout=120)
    return pid


def allocate_parties(admin):
    """Reuse or allocate one local party per role; the writer receives CanActAs on each."""
    try:
        get(BASE, '/v2/users/' + WRITER, admin)
    except HTTPError as exc:
        if exc.code != 404:
            raise
        ensure_user(WRITER, [])
    known = [row['party'] for row in get(BASE, '/v2/parties', admin)['partyDetails'] if row.get('isLocal')]
    parties = {}
    for role in ROLES:
        hint = 'cantongrid-predge-' + role
        matches = [party for party in known if party.startswith(hint + '::')]
        if len(matches) > 1:
            raise ValueError('Example party hint is ambiguous')
        parties[role] = matches[0] if matches else request(BASE, '/v2/parties', admin, body={
            'partyIdHint': hint, 'identityProviderId': '', 'userId': WRITER})['partyDetails']['party']
    ensure_user(WRITER, [right('CanActAs', p) for p in parties.values()])
    ensure_user(SOURCE_USER, [right('CanReadAs', p) for p in parties.values()])
    return parties


def active(parties):
    """Read both example templates at ledger end as the read-only source user."""
    offset = get(BASE, '/v2/state/ledger-end', token())['offset']
    selection = {'cumulative': [{'identifierFilter': {'TemplateFilter': {'value': {
        'templateId': template_id(entity)}}}} for entity in ENTITIES]}
    rows = request(BASE, '/v2/state/active-contracts?limit=100', token(SOURCE_USER), body={
        'activeAtOffset': offset,
        'eventFormat': {'filtersByParty': {p: selection for p in parties.values()}, 'verbose': True}})
    events = {}
    for row in rows:
        entry = row.get('contractEntry', {})
        if 'JsActiveContract' in entry:
            created = entry['JsActiveContract']['createdEvent']
            events[created['contractId']] = created
        elif entry and 'JsEmpty' not in entry:
            raise ValueError('Unexpected incomplete or reassigned entry in the example scope')
    return list(events.values())


def seed(parties, pid):
    """Create the settlement and auditor records in one transaction, once."""
    if not active(parties):
        commands = [
            {'CreateCommand': {'templateId': template_id('SettlementRecord'),
                               'createArguments': ledger_arguments(payload('settlement-payload.json'), parties)}},
            {'CreateCommand': {'templateId': template_id('AuditorRecord'),
                               'createArguments': ledger_arguments(payload('audit-payload.json'), parties)}}]
        request(BASE, '/v2/commands/submit-and-wait-for-transaction', token(WRITER), body={
            'commands': {'commandId': COMMAND_ID, 'userId': WRITER, 'actAs': [parties['operator']],
                         'packageIdSelectionPreference': [pid], 'commands': commands}}, timeout=120)
    events = active(parties)
    expected = {'SettlementRecord': ledger_arguments(payload('settlement-payload.json'), parties),
                'AuditorRecord': ledger_arguments(payload('audit-payload.json'), parties)}
    for event in events:
        wanted = expected.get(event['templateId'].rsplit(':', 1)[1], {})
        if any(event['createArgument'].get(field) != wanted.get(field) for field in CHECKED_FIELDS if field in wanted):
            raise ValueError('A seeded record differs from its payload file; review before reusing it')
    entities = sorted(event['templateId'].rsplit(':', 1)[1] for event in events)
    if entities != sorted(ENTITIES):
        raise ValueError('Example scope holds records other than the two seeded ones; nothing was replaced')
    if any(not event['templateId'].startswith(pid + ':') for event in events):
        raise ValueError('Seeded records use another package version')
    return {event['templateId'].rsplit(':', 1)[1]: event['contractId'] for event in events}


def reader_sql():
    """Adapt the shared reader setup to this example's own database and role."""
    sql = (ROOT / 'dev/pqs-reader.sql').read_text()
    sql = sql.replace("current_database() <> 'pqs'", f"current_database() <> '{DATABASE}'")
    sql = sql.replace('DATABASE pqs ', f'DATABASE {DATABASE} ')
    sql = sql.replace("'cantongrid_pqs_reader', 'pqs',", f"'{READER}', '{DATABASE}',")
    sql = sql.replace('cantongrid_pqs_reader', READER)
    return sql.replace('local-pqs-reader', READER_PASSWORD)


def compose():
    """Compose command for this example's own exporter project."""
    return ['docker', 'compose', '--progress', 'plain', '-p', 'cantongrid-predge',
            '-f', str(EXAMPLE / 'compose.yaml')]


def source_ready():
    """Require exporter, pool and stream health before using the source."""
    try:
        with open_local(f'http://127.0.0.1:{SOURCE_PORT}/readyz', timeout=3) as response:
            data = json.load(response)
        return data.get('status') == 'ok' and all(
            data.get(key) is True for key in ('grpc_up', 'jdbc_connection_pool_up', 'stream_up'))
    except (OSError, ValueError, URLError):
        return False


def start_source():
    """Create the database, write the source profile, start Scribe and install the read-only role."""
    write_private(DIRECTORY / 'source.conf', source_config(SOURCE_USER, '*', '!*', DATABASE))
    subprocess.run(pg_command(tuples=False), check=True, text=True, env=ENV, input=f"""
SELECT 'CREATE DATABASE {DATABASE} OWNER pqs_owner'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = '{DATABASE}')\\gexec
""")
    subprocess.run(pg_command(DATABASE, tuples=False), check=True, text=True, env=ENV, input=f"""
REVOKE CONNECT, TEMPORARY ON DATABASE {DATABASE} FROM PUBLIC;
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
""")
    subprocess.run([*compose(), 'up', '-d', '--force-recreate'], check=True, env=ENV,
                   stdout=subprocess.DEVNULL)
    deadline = time.monotonic() + 120
    while not source_ready():
        if time.monotonic() > deadline:
            raise ValueError('Predge PQS source did not become ready')
        time.sleep(1)
    subprocess.run(pg_command(DATABASE, tuples=False), input=reader_sql(), text=True, check=True, env=ENV)


def setup():
    """Prepare the ledger fixture and its PQS source; return the saved private context."""
    admin = token()
    pid = upload_dar(admin)
    parties = allocate_parties(admin)
    contracts = seed(parties, pid)
    start_source()
    context = {'packageId': pid, 'parties': parties, 'contracts': contracts}
    write_private(DIRECTORY / 'context.json', context)
    return context
