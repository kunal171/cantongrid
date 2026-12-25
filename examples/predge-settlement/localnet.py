#!/usr/bin/env python3
"""Run the Predge stand-in on LocalNet: ledger records -> PQS -> CantonGrid -> four-party API checks.

Prerequisites: `python3 scripts/dev.py localnet up`, `pqs up`, `storage up`, the built
example DAR and the CantonGrid binary. Ledger writes need --allow-ledger-writes.
"""
import argparse
import hashlib
import json
import os
import secrets
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.request import Request

import predge_ledger as ledger
from devtools.checks.pipeline import application_token
from devtools.common import ENV, write_private
from devtools.http import open_local
from devtools.ledger import token

ROOT, EXAMPLE, DIRECTORY = ledger.ROOT, ledger.EXAMPLE, ledger.DIRECTORY
BINARY = Path(os.environ.get('CANTONGRID_BIN', ROOT / 'target/debug/cantongrid')).resolve()
API = 'http://127.0.0.1:18892'
POLICY = 'settlement_split'
# Expected (settlements, auditRecords) per principal, from the Daml signatories/observers.
EXPECTED = {'operator': (1, 1), 'payer': (1, 0), 'provider': (1, 0), 'auditor': (0, 1), 'outsider': (0, 0)}
AMOUNTS = ('amount', 'amountOwed', 'amountRefunded')


def identity(context):
    """Name the source stream and model namespace after the package and parties.

    A LocalNet reset or rebuilt DAR then gets a fresh stream and namespace instead
    of colliding with the stored definition of an earlier run.
    """
    material = json.dumps({'package': context['packageId'], 'parties': context['parties']}, sort_keys=True)
    suffix = hashlib.sha256(material.encode()).hexdigest()[:12]
    return {'source': 'predge-' + suffix, 'namespace': 'predge_' + suffix}


def keys():
    """Create the API signing and cursor keys once; they stay in the private directory."""
    path = DIRECTORY / 'keys.json'
    if not path.exists():
        write_private(path, {'apiKey': secrets.token_hex(32), 'cursorKey': secrets.token_hex(32)})
    return json.loads(path.read_text())


def environment():
    """Pass credentials to Rust children through the environment, never through arguments."""
    secret = keys()
    return {**os.environ,
            'CANTONGRID_SOURCE_TOKEN': token(ledger.SOURCE_USER, 3600),
            'CANTONGRID_PREDGE_PQS_URL': (f'host=127.0.0.1 port=5441 user={ledger.READER} '
                                          f'password={ledger.READER_PASSWORD} dbname={ledger.DATABASE}'),
            'CANTONGRID_DESTINATION_URL': ('host=127.0.0.1 port=5442 user=cantongrid_owner '
                                           'password=local-cantongrid-only dbname=cantongrid'),
            'CANTONGRID_PREDGE_API_KEY': secret['apiKey'], 'CANTONGRID_PREDGE_CURSOR_KEY': secret['cursorKey']}


def cli(*args):
    """Run one CantonGrid CLI command; a failure reports only the subcommand."""
    result = subprocess.run([str(BINARY), *map(str, args)], env=environment(), capture_output=True, text=True)
    if result.returncode:
        raise ValueError('CantonGrid command failed: ' + ' '.join(str(a) for a in args[:2]))
    return result.stdout


def configure(context):
    """Write runtime, grants and the package-pinned model file for this run."""
    parties = context['parties']
    selected = list(parties.values())
    names = identity(context)
    templates = [{'package_id': context['packageId'], 'module': ledger.MODULE, 'entity': entity}
                 for entity in ledger.ENTITIES]
    runtime = {'version': 1, 'authorization': {
        'endpoint': ledger.BASE, 'user': ledger.SOURCE_USER, 'source': names['source'], 'network': 'localnet',
        'generation': 1, 'parties': selected, 'credential_env': 'CANTONGRID_SOURCE_TOKEN'},
        'source_database_env': 'CANTONGRID_PREDGE_PQS_URL', 'destination_database_env': 'CANTONGRID_DESTINATION_URL',
        'source_health': f'http://127.0.0.1:{ledger.SOURCE_PORT}/readyz', 'templates': templates,
        'page_size': 8, 'history': 'snapshot_forward_partial', 'archive_policy': 'prior_create_current_grants',
        'payload': 'raw_json', 'retention': 'retain_while_authorized',
        'api': {'bind': API.removeprefix('http://'), 'issuer': 'cantongrid-local-check',
                'audience': 'cantongrid-api-check', 'token_key_env': 'CANTONGRID_PREDGE_API_KEY',
                'cursor_key_env': 'CANTONGRID_PREDGE_CURSOR_KEY', 'grants_file': 'grants.json'}}
    write_private(DIRECTORY / 'runtime.json', runtime)
    grants_path = DIRECTORY / 'grants.json'
    epoch = json.loads(grants_path.read_text())['epoch'] + 1 if grants_path.exists() else 1
    write_private(grants_path, {'version': 1, 'epoch': epoch, 'principals': {
        role: {'enabled': True, 'parties': selected if role == 'operator' else [parties[role]]}
        for role in ledger.ROLES}})
    models = json.loads((EXAMPLE / 'models.json').read_text())
    pinned = {**models, 'models': [{**model, 'template': {**model['template'], 'package_id': context['packageId']}}
                                   for model in models['models']]}
    write_private(DIRECTORY / 'models.json', pinned)
    write_private(DIRECTORY / 'split-policy.json', json.loads((EXAMPLE / 'split-policy.json').read_text()))
    return runtime, pinned


def checkpoint(source):
    """Read this source's persisted cursor from the destination database."""
    sql = "SELECT checkpoint FROM cantongrid.streams WHERE definition->>'source' = :'source';"
    command = ['docker', 'compose', '-p', 'cantongrid-storage', '-f', str(ROOT / 'dev/storage.compose.yaml'),
               'exec', '-T', 'postgres', 'psql', '-XqAt', '-U', 'cantongrid_owner', '-d', 'cantongrid',
               '-v', 'ON_ERROR_STOP=1', '-v', 'source=' + source]
    result = subprocess.run(command, input=sql, env=ENV, text=True, capture_output=True, check=True)
    return result.stdout.strip()


def wait(check, description, timeout=120):
    """Poll observable state within a bound, never a fixed sleep."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            if check():
                return
        except (HTTPError, URLError, ConnectionError, ValueError, subprocess.CalledProcessError):
            pass
        time.sleep(0.5)
    raise ValueError(description)


def index_snapshot(source):
    """Repeat one-shot indexing until the snapshot phase of the cursor is finished."""
    def complete():
        cli('index', DIRECTORY / 'runtime.json', '--once')
        saved = checkpoint(source)
        return bool(saved) and not json.loads(saved)['snapshot']
    wait(complete, 'Snapshot did not complete; check source rights and readiness')


def install_models(models, namespace):
    """Register, install and bind both models, then pin the policy manifest from preflight."""
    cli('models', 'register', DIRECTORY / 'models.json', '--namespace', namespace,
        '--database-env', 'CANTONGRID_DESTINATION_URL')
    for model in models['models']:
        cli('models', 'install', namespace, model['name'], model['revision'],
            '--database-env', 'CANTONGRID_DESTINATION_URL')
        cli('models', 'bind', DIRECTORY / 'runtime.json', namespace, model['name'], model['revision'])
    preflight = json.loads(cli('reconcile', 'preflight', DIRECTORY / 'split-policy.json',
                               DIRECTORY / 'models.json', namespace, 'settlements'))['preflight']
    write_private(DIRECTORY / 'policies.json', {'version': 1, 'policies': [{
        'name': POLICY, 'namespace': namespace, 'model': 'settlements', 'model_revision': 1,
        'model_fingerprint': preflight['model']['fingerprint'], 'policy_file': 'split-policy.json',
        'policy_fingerprint': preflight['policy']['fingerprint']}]})
    runtime = json.loads((DIRECTORY / 'runtime.json').read_text())
    write_private(DIRECTORY / 'runtime.json', {**runtime, 'reconciliation_file': 'policies.json'})
    return preflight['fingerprint']


def api(principal, path, body):
    """POST as one application principal; return (status, JSON body) without printing either."""
    bearer = application_token(principal, keys()['apiKey'])
    request = Request(API + path, data=json.dumps(body).encode(), headers={
        'Authorization': 'Bearer ' + bearer, 'Content-Type': 'application/json'})
    try:
        with open_local(request, timeout=20) as response:
            if response.headers.get('Cache-Control') != 'no-store':
                raise ValueError('Private API response must not be cacheable')
            return response.status, json.load(response)
    except HTTPError as error:
        return error.code, None


def rows(principal, namespace, model):
    """Read one model's visible rows for a principal (the fixture holds at most one per model)."""
    status, body = api(principal, f'/v1/models/{namespace}/{model}/query', {'limit': 25, 'cursor': None, 'filters': {}})
    if status != 200:
        raise ValueError(f'Model query returned HTTP {status}')
    if body.get('nextCursor'):
        raise ValueError('Unexpected second page in the two-record fixture')
    return body['items']


@contextmanager
def process(command):
    """Run serve or index as a child and always stop it afterwards."""
    child = subprocess.Popen([str(BINARY), command, str(DIRECTORY / 'runtime.json')], env=environment(),
                             stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        yield child
    finally:
        if child.poll() is None:
            child.terminate()
            try:
                child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()


def check_values(item, expected):
    """Compare amounts and canonical bytes exactly as strings; return the canonical digest."""
    values = item['values']
    for field in AMOUNTS:
        if field in expected and values[field] != expected[field]:
            raise ValueError(f'{field} changed between ledger and API')
    if values['canonical'].encode() != expected['canonical'].encode():
        raise ValueError('canonical text is not byte-identical')
    return hashlib.sha256(values['canonical'].encode()).hexdigest()


def verify(context, definition):
    """Check every principal's view, exact values, and reconciliation scope rules."""
    settlement, audit = ledger.payload('settlement-payload.json'), ledger.payload('audit-payload.json')
    namespace = identity(context)['namespace']
    wait(lambda: len(rows('operator', namespace, 'settlements')) == 1
         and len(rows('operator', namespace, 'auditRecords')) == 1,
         'Both records did not reach the operator view')
    views, digests = {}, set()
    for principal, (settlements, audits) in EXPECTED.items():
        seen = (rows(principal, namespace, 'settlements'), rows(principal, namespace, 'auditRecords'))
        if (len(seen[0]), len(seen[1])) != (settlements, audits):
            raise ValueError(f'{principal} sees an unexpected set of records')
        if seen[0] and seen[0][0]['contractId'] != context['contracts']['SettlementRecord']:
            raise ValueError('Settlement row is not the seeded contract')
        if seen[1] and seen[1][0]['contractId'] != context['contracts']['AuditorRecord']:
            raise ValueError('Auditor row is not the seeded contract')
        digests |= {check_values(item, settlement) for item in seen[0]}
        digests |= {check_values(item, audit) for item in seen[1]}
        views[principal] = {'settlements': settlements, 'auditRecords': audits}
    status, report = api('operator', f'/v1/reconciliation/{POLICY}/query', {})
    if status != 200 or report['comparison'] != 'satisfied' or report['definitionFingerprint'] != definition:
        raise ValueError('Operator reconciliation was not satisfied for the pinned definition')
    denied = {principal: api(principal, f'/v1/reconciliation/{POLICY}/query', {})[0]
              for principal in ('payer', 'provider', 'auditor', 'outsider')}
    if set(denied.values()) != {403}:
        raise ValueError('A partial-scope principal was not refused reconciliation')
    if api('payer', '/v1/reconciliation/unknown/query', {})[0] != 403:
        raise ValueError('Partial-scope refusal reveals which policy names exist')
    return {'views': views, 'canonicalSha256': sorted(digests), 'reconciliation': {
        'operator': {'status': 200, 'comparison': report['comparison'], 'coverage': report.get('coverage'),
                     'contracts': report.get('contracts'), 'checks': report.get('checks')},
        'partialScopeStatus': denied}}


def evidence(context, definition, result):
    """Write the committed evidence file: no party IDs, contract IDs, tokens or keys."""
    images = subprocess.run(['docker', 'compose', '-p', 'cantongrid-predge', '-f', str(EXAMPLE / 'compose.yaml'),
                             'config', '--images'], capture_output=True, text=True, check=True).stdout.split()
    return {'result': 'passed', 'environment': 'disposable LocalNet (Splice 0.6.11 profile)',
            'note': 'Stand-in Daml contract, not Predge code; no real tokens, no signature verification.',
            'darSha256': hashlib.sha256(ledger.DAR.read_bytes()).hexdigest(), 'packageId': context['packageId'],
            'pqsImage': images[0] if images else None, 'policyDefinitionFingerprint': definition,
            'amountsExact': True, 'canonicalByteIdentical': True, **result}


def run():
    """Set up, index, serve and verify; leave volumes and the private directory in place."""
    if not BINARY.exists() or not ledger.DAR.exists():
        raise ValueError('Build the CantonGrid binary and the example DAR first')
    print('Preparing ledger records and the Predge PQS source')
    context = ledger.setup()
    _, models = configure(context)
    names = identity(context)
    print('Indexing the snapshot and installing models')
    cli('storage', 'init', '--database-env', 'CANTONGRID_DESTINATION_URL')
    index_snapshot(names['source'])
    definition = install_models(models, names['namespace'])
    print('Starting the API and checking all five principals')
    with process('serve'), process('index'):
        result = verify(context, definition)
    path = EXAMPLE / 'localnet-evidence.json'
    path.write_text(json.dumps(evidence(context, definition, result), indent=2) + '\n')
    print('PASS: payer, provider, auditor and outsider see only their records; amounts and canonical exact')
    print('PASS: operator reconciliation satisfied; partial-scope principals refused with 403')
    print(f'Evidence: {path.relative_to(ROOT)}')


def redact(text, context):
    """Replace party IDs, contract IDs and the run's namespace with role labels."""
    labels = {**{party: f'<{role} party>' for role, party in context['parties'].items()},
              **{cid: f'<{entity} contract id>' for entity, cid in context['contracts'].items()},
              identity(context)['namespace']: '<namespace>'}
    for value, label in labels.items():
        text = text.replace(value, label)
    return text


def responses():
    """Save each principal's raw API responses, redacted, for sharing (read-only; no ledger writes)."""
    context = json.loads((DIRECTORY / 'context.json').read_text())
    namespace = identity(context)['namespace']
    query = {'limit': 25, 'cursor': None, 'filters': {}}
    result = {}
    # Reconciliation answers 503 without a running indexer, so start both, as in run().
    with process('serve'), process('index'):
        wait(lambda: api('operator', f'/v1/reconciliation/{POLICY}/query', {})[0] == 200,
             'API or reconciliation did not become ready')
        for principal in ledger.ROLES:
            calls = {model: api(principal, f'/v1/models/{namespace}/{model}/query', query)
                     for model in ('settlements', 'auditRecords')}
            calls['reconciliation'] = api(principal, f'/v1/reconciliation/{POLICY}/query', {})
            result[principal] = {name: {'status': status, 'body': body} for name, (status, body) in calls.items()}
    text = redact(json.dumps({'requests': {
        'models': f'POST /v1/models/<namespace>/<model>/query {json.dumps(query)}',
        'reconciliation': f'POST /v1/reconciliation/{POLICY}/query {{}}'}, 'responses': result}, indent=2), context)
    statuses = {principal: calls['reconciliation']['status'] for principal, calls in result.items()}
    if statuses != {role: 200 if role == 'operator' else 403 for role in ledger.ROLES}:
        raise ValueError('Reconciliation statuses differ from the verified run; responses not saved')
    if any(value in text for value in [*context['parties'].values(), *context['contracts'].values()]):
        raise ValueError('Redaction left a party or contract ID in the responses')
    path = EXAMPLE / 'localnet-responses.json'
    path.write_text(text + '\n')
    print(f'Responses: {path.relative_to(ROOT)}')


def main():
    """Require explicit opt-in before any ledger write."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('command', choices=['run', 'responses'])
    parser.add_argument('--allow-ledger-writes', action='store_true')
    args = parser.parse_args()
    if args.command == 'responses':
        responses()
        return
    if not args.allow_ledger_writes:
        parser.error('run creates parties and records; pass --allow-ledger-writes for the disposable LocalNet')
    run()


if __name__ == '__main__':
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        reason = str(error) if isinstance(error, ValueError) else type(error).__name__
        print(f'Predge example failed: {reason}')
        raise SystemExit(1) from None
