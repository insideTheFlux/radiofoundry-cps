#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 insideTheFlux
#
# The radios of a RadioFoundry checkout and where each keeps its codeplug, which the web site has in data/radios.json.
#   python3 radios.py CHECKOUT > radios.json
# Needs Python 3.11 or newer and make, as RadioFoundry's own tools do.
import json
import os
import sys

checkout = os.path.abspath(sys.argv[1])
sys.path.insert(0, os.path.join(checkout, "tools"))
sys.dont_write_bytecode = True
os.chdir(checkout)
import boards  # noqa: E402

radios = [{"id": i, "codeplug": b.codeplug()} for i, b in boards.load().items() if not b.data.get("part_of")]
json.dump({"radios": radios}, sys.stdout, indent=1)
