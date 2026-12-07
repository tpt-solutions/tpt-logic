"""Tests for the Python binding. Run with: python -m unittest discover -s tpt-logic-ffi/python"""

import unittest

import tpt_logic
from tpt_logic import Contract, ContractViolation, TptLogicError

WEDGE_REQUIRES_OK = """{
  "variables": [ { "name": "diagnosis_confidence", "domain": "real" } ],
  "requires": [ { "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
                  "constant": "-0.96", "op": "==" } ],
  "ensures":  [ { "label": "C1",
                  "terms": [ { "coeff": "1", "var": "diagnosis_confidence" } ],
                  "constant": "-0.95", "op": ">=" } ]
}"""

WEDGE_REQUIRES_LOW = WEDGE_REQUIRES_OK.replace('"-0.96"', '"-0.94"')


class TptLogicBindingTests(unittest.TestCase):
    def test_abi_version_matches(self):
        self.assertEqual(tpt_logic.abi_version(), tpt_logic.ABI_VERSION)

    def test_proven_contract_reports_counts(self):
        with Contract.from_json(WEDGE_REQUIRES_OK) as c:
            proof = c.verify()
        self.assertEqual(proof.proven, 1)
        self.assertGreaterEqual(proof.steps, 0)

    def test_violation_raises_with_failing_index(self):
        with Contract.from_json(WEDGE_REQUIRES_LOW) as c:
            with self.assertRaises(ContractViolation) as ctx:
                c.verify()
        self.assertEqual(ctx.exception.index, 0)
        self.assertEqual(ctx.exception.code, tpt_logic.ERR_VIOLATED)

    def test_natural_language_clauses_become_ensures(self):
        with Contract.from_natural("x >= 1; y == 2") as c:
            # With no requires, x >= 1 is refuted by x = 0.
            with self.assertRaises(ContractViolation) as ctx:
                c.verify()
        self.assertEqual(ctx.exception.index, 0)

    def test_malicious_input_is_reported_with_its_code(self):
        duplicate_keys = '{"ensures": [], "ensures": []}'
        with self.assertRaises(TptLogicError) as ctx:
            Contract.from_json(duplicate_keys)
        self.assertEqual(ctx.exception.code, tpt_logic.ERR_MALICIOUS)

    def test_syntax_error_is_reported(self):
        with self.assertRaises(TptLogicError) as ctx:
            Contract.from_natural("%%%")
        self.assertEqual(ctx.exception.code, tpt_logic.ERR_SYNTAX)

    def test_closed_contract_refuses_to_verify(self):
        c = Contract.from_natural("x >= 1")
        c.close()
        c.close()  # closing twice is safe
        with self.assertRaises(TptLogicError) as ctx:
            c.verify()
        self.assertEqual(ctx.exception.code, tpt_logic.ERR_INVALID_HANDLE)


if __name__ == "__main__":
    unittest.main()
