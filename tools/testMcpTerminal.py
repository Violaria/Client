#!/usr/bin/env python3
"""Exercise MCP controls without sampling a model in an existing acceptance Host."""

import argparse
import json
import os
from pathlib import Path
from ptyTerminal import Screen

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--base', required=True)
p.add_argument('--session', required=True)
p.add_argument('--evidence', type=Path, required=True)
p.add_argument('--mode', choices=['local', 'remote'], required=True)
a = p.parse_args()
reports = []
for language in ('en', 'zh-Hans', 'la'):
    s = Screen(
        json.loads(a.base) + ['--lang', language, 'session', 'open', a.session],
        {**os.environ, 'TERM': 'xterm-256color'},
    )
    try:
        s.until(lambda: a.session.encode() in s.output)
        s.send(b'\x15')
        s.paste('/mcp')
        s.drain(0.3)
        s.send(b'\x13')
        s.until(lambda: b'helpers' in s.output and b'knowledge' in s.output)
        s.send(b'\x1b')
        s.send(b'\x15')
        s.paste('/mcp probe helpers')
        s.drain(0.3)
        s.send(b'\x13')
        s.until(lambda: b'inputSchema' in s.output)
        s.finish()
        reports.append({'language': language, 'list': True, 'probe': True, 'terminalRestored': True})
        (a.evidence / f'mcp-terminal-{a.mode}-{language}.ansi').write_bytes(s.output)
    finally:
        s.close()
(a.evidence / f'mcp-terminal-{a.mode}.json').write_text(json.dumps(reports, indent=2) + '\n')
print(json.dumps({'mode': a.mode, 'terminal': reports}))
