import importlib.util
import json
from pathlib import Path
import unittest


spec = importlib.util.spec_from_file_location(
    "gate", Path(__file__).resolve().parents[1] / "check-live-node-log.py"
)
gate = importlib.util.module_from_spec(spec)
spec.loader.exec_module(gate)


class LiveLogTests(unittest.TestCase):
    def setUp(self):
        self.receipt = {
            "gate": "real_node_cli_interoperability", "passed": True,
            "checks": gate.CHECKS, "check_count": len(gate.CHECKS),
            "node_commit": "3dcb9f535199bb102e7e9ce4b3d4b1e2ac2e93e5",
            "cmns_version": {"client_rev": "1d15d69"},
        }
        self.summary = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1s\n"

    def log(self):
        return "test real_node_cli_interoperability ... child: cmns version\nraw child output\n" + json.dumps(self.receipt) + "\nok\n\n" + self.summary

    def test_noisy_output_passes_without_named_ok_line(self):
        gate.validate(self.log())

    def test_empty_filtered_ignored_or_extra_tests_fail(self):
        for summary in ["", self.summary.replace("1 passed", "0 passed"),
                        self.summary.replace("1 passed", "2 passed"),
                        self.summary.replace("0 ignored", "1 ignored"),
                        self.summary.replace("0 filtered", "1 filtered"),
                        self.summary * 2]:
            with self.subTest(summary=summary), self.assertRaises(ValueError):
                gate.validate(json.dumps(self.receipt) + "\n" + summary)

    def test_missing_duplicate_incomplete_or_failed_receipts_fail(self):
        for receipt in ["", json.dumps(self.receipt) + "\n" + json.dumps(self.receipt),
                        json.dumps(dict(self.receipt, checks=gate.CHECKS[:-1])),
                        json.dumps(dict(self.receipt, passed=False)),
                        json.dumps(dict(self.receipt, check_count=17)),
                        json.dumps(dict(self.receipt, node_commit="wrong")),
                        json.dumps(dict(self.receipt, cmns_version={"client_rev": "old"}))]:
            with self.subTest(receipt=receipt), self.assertRaises(ValueError):
                gate.validate(receipt + "\n" + self.summary)

    def test_skip_or_hidden_filtered_result_fails(self):
        for extra in ["SKIPPED: missing binary\n", "earlier result: 2 filtered out\n"]:
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                gate.validate(extra + self.log())


if __name__ == "__main__":
    unittest.main()
