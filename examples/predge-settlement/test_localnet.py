"""Credential-free checks for the Predge LocalNet runner's pure helpers."""
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import localnet
import predge_ledger as ledger

PARTIES = {role: f'{role}-party::1220abc' for role in ledger.ROLES}


class LedgerArgumentTests(unittest.TestCase):
    def test_placeholders_become_parties_and_other_values_stay_identical(self):
        example = ledger.payload('settlement-payload.json')
        result = ledger.ledger_arguments(example, PARTIES)
        self.assertEqual(result['payer'], PARTIES['payer'])
        self.assertEqual(result['operator'], PARTIES['operator'])
        for field in ('amount', 'amountOwed', 'amountRefunded', 'canonical', 'issuedAt', 'paymentReference'):
            self.assertEqual(result[field], example[field])
        self.assertEqual(example['payer'], 'Payer', 'input payload must not be mutated')

    def test_audit_payload_only_names_operator_and_auditor(self):
        result = ledger.ledger_arguments(ledger.payload('audit-payload.json'), PARTIES)
        self.assertEqual({result['operator'], result['auditor']}, {PARTIES['operator'], PARTIES['auditor']})
        self.assertNotIn('payer', result)

    def test_unknown_placeholder_is_rejected(self):
        with self.assertRaises(ValueError):
            ledger.ledger_arguments({'payer': 'Somebody'}, PARTIES)


class ReaderSqlTests(unittest.TestCase):
    def test_reader_targets_only_the_example_database_and_role(self):
        sql = ledger.reader_sql()
        self.assertNotIn('cantongrid_pqs_reader', sql)
        self.assertNotIn('local-pqs-reader', sql)
        self.assertNotIn('DATABASE pqs ', sql)
        self.assertNotIn("'pqs'", sql)
        self.assertIn(f"current_database() <> '{ledger.DATABASE}'", sql)


class IdentityTests(unittest.TestCase):
    def test_new_parties_or_package_get_a_new_stream_and_namespace(self):
        base = localnet.identity({'packageId': 'p1', 'parties': PARTIES})
        self.assertEqual(base, localnet.identity({'packageId': 'p1', 'parties': dict(PARTIES)}))
        self.assertNotEqual(base, localnet.identity({'packageId': 'p2', 'parties': PARTIES}))
        moved = {**PARTIES, 'payer': 'payer-party::1220def'}
        self.assertNotEqual(base['source'], localnet.identity({'packageId': 'p1', 'parties': moved})['source'])
        self.assertRegex(base['namespace'], r'^predge_[0-9a-f]{12}$')


class VerificationTests(unittest.TestCase):
    def test_amount_or_canonical_drift_is_rejected(self):
        expected = ledger.payload('settlement-payload.json')
        item = {'values': {field: expected[field] for field in (*localnet.AMOUNTS, 'canonical')}}
        localnet.check_values(item, expected)
        for field, value in [('amountRefunded', '7499999999999999999'), ('canonical', expected['canonical'] + ' ')]:
            changed = {'values': {**item['values'], field: value}}
            with self.assertRaises(ValueError):
                localnet.check_values(changed, expected)

    def test_expected_views_match_the_daml_observers(self):
        self.assertEqual(localnet.EXPECTED['payer'], (1, 0))
        self.assertEqual(localnet.EXPECTED['auditor'], (0, 1))
        self.assertEqual(localnet.EXPECTED['outsider'], (0, 0))
        self.assertEqual(set(localnet.EXPECTED), set(ledger.ROLES))

    def test_evidence_contains_no_party_or_contract_ids(self):
        context = {'packageId': 'pkg', 'parties': PARTIES, 'contracts': {'SettlementRecord': 'cid-1'}}
        result = {'views': {}, 'canonicalSha256': [], 'reconciliation': {}}
        completed = type('R', (), {'stdout': 'scribe@sha256:x\n'})()
        with tempfile.TemporaryDirectory() as directory:
            dar = Path(directory) / 'example.dar'
            dar.write_bytes(b'not a real dar')
            with patch.object(ledger, 'DAR', dar), patch.object(localnet.subprocess, 'run', return_value=completed):
                text = json.dumps(localnet.evidence(context, 'def', result))
        for secret in [*PARTIES.values(), 'cid-1']:
            self.assertNotIn(secret, text)


class RedactionTests(unittest.TestCase):
    def test_parties_contracts_and_namespace_become_labels(self):
        context = {'packageId': 'pkg', 'parties': PARTIES, 'contracts': {'SettlementRecord': 'cid-1'}}
        namespace = localnet.identity(context)['namespace']
        text = localnet.redact(json.dumps({'payer': PARTIES['payer'], 'id': 'cid-1', 'path': namespace}), context)
        self.assertEqual(json.loads(text), {'payer': '<payer party>', 'id': '<SettlementRecord contract id>',
                                            'path': '<namespace>'})


if __name__ == '__main__':
    unittest.main()
