#!/usr/bin/env python3
"""Require the complete, unfiltered real-node target and its command receipt."""

import json
from pathlib import Path
import re
import sys


CHECKS = [
    "version", "whoami", "node status", "node status human",
    "api status without sidecar", "dataset list", "dataset list cursor",
    "dataset show", "cap list", "cap list cursor", "cap show dataset",
    "cap show plugin", "dataset show invalid namespace",
    "node status unenrolled key", "sidecar status absent", "cap list stopped node",
]


def validate(text):
    if "SKIPPED" in text or re.search(r"\b[1-9][0-9]* filtered out\b", text):
        raise ValueError("the gate contains skipped or filtered tests")
    summaries = re.findall(r"^test result: .*", text, re.MULTILINE)
    expected = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out;"
    if len(summaries) != 1 or not summaries[0].startswith(expected):
        raise ValueError("expected exactly one summary with exactly one passing test")
    receipts = []
    for line in text.splitlines():
        try:
            value = json.loads(line)
        except ValueError:
            continue
        if isinstance(value, dict) and value.get("gate") == "real_node_cli_interoperability":
            receipts.append(value)
    if len(receipts) != 1:
        raise ValueError("expected exactly one real-node command receipt")
    receipt = receipts[0]
    if receipt.get("passed") is not True or receipt.get("checks") != CHECKS or receipt.get("check_count") != len(CHECKS):
        raise ValueError("every expected command check must pass exactly once")
    if receipt.get("node_commit") != "3dcb9f535199bb102e7e9ce4b3d4b1e2ac2e93e5":
        raise ValueError("wrong node provenance")
    if receipt.get("cmns_version", {}).get("client_rev") != "1d15d69":
        raise ValueError("wrong client provenance")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: check-live-node-log.py <raw node-binary cargo log>")
    validate(Path(sys.argv[1]).read_text())
    print("real-node gate: exactly one parent and all 16 command checks passed")
