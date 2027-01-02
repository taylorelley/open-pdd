#!/usr/bin/env python3
"""Tidy the traces `quint run` wrote: one line each, without the date."""
import json
import pathlib
import sys

for path in sorted(pathlib.Path(sys.argv[1]).glob("*.itf.json")):
    trace = json.loads(path.read_text())
    trace["#meta"] = {"format": "ITF", "source": "design/grant.qnt"}
    path.write_text(json.dumps(trace, separators=(",", ":"), sort_keys=True) + "\n")
