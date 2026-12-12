#!/usr/bin/env python3
"""Exercise translated research controls in a real PTY with isolated Armillarium instances."""

import argparse, json, os, re, signal, sqlite3, tempfile
from pathlib import Path
from ptyTerminal import Screen
import serverKey

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, required=True)
p.add_argument('--serverBinary', type=Path, required=True)
a = p.parse_args()
for language in ('en', 'zh-Hans', 'la'):
    with tempfile.TemporaryDirectory(prefix='armillary-research-tui-') as tmp:
        root = Path(tmp)
        scope = root / 'scope with spaces.json'
        scope.write_text(
            json.dumps(
                dict(
                    Id='terminal-research-scope',
                    Revision=1,
                    PublicWeb=False,
                    AllowedOrigins=['http://127.0.0.1:9999'],
                    AllowedPorts=[9999],
                    EgressRef='lan',
                    MaxRedirects=2,
                    TimeoutMs=1000,
                    MaxWireBytes=4096,
                    MaxDecodedBytes=8192,
                    MaxTextBytes=4096,
                )
            )
        )
        env = {
            **os.environ,
            'TERM': 'xterm-256color',
            'XDG_CONFIG_HOME': str(root / 'config'),
            'XDG_STATE_HOME': str(root / 'state'),
        }
        with serverKey.isolated(
            a.serverBinary.resolve(),
            root / 'host',
            Workspaces={'work': str(root)},
            ResearchEgress={'lan': {'Mode': 'Direct'}},
        ) as (url, key):
            screen = Screen(
                [
                    str(a.binary.resolve()),
                    '--server',
                    url,
                    '--key-file',
                    str(key),
                    '--lang',
                    language,
                    'session',
                    'open',
                ],
                env,
            )
            try:
                screen.until(lambda: screen.shows('F2'), 20)
                screen.send(b'\x1b')
                screen.paste('/research Providers')
                screen.drain(0.6)
                screen.send(b'\x13')
                screen.until(lambda: b'Searxng' in screen.output, 20)
                screen.send(b'\x1b')
                screen.paste(f'/config Publish ResearchScopes --File "{scope}"')
                screen.drain(0.6)
                screen.send(b'\x13')

                def published():
                    with sqlite3.connect(root / 'host' / 'data' / 'armillarium.sqlite3') as db:
                        return (
                            db.execute(
                                "SELECT COUNT(*) FROM configs WHERE kind='ResearchScopes' AND id='terminal-research-scope' AND revision=1"
                            ).fetchone()[0]
                            == 1
                        )

                screen.until(published, 20)
                screen.resize(112, 35)
                screen.process.send_signal(signal.SIGWINCH)
                screen.until(lambda: b'terminal-research-scope' in screen.output, 20)
                screen.send(b'\x1b')
                screen.output.clear()
                screen.paste('/config Get ResearchScopes terminal-research-scope --Revision 1')
                screen.drain(0.6)
                screen.send(b'\x13')
                screen.resize(110, 35)
                screen.process.send_signal(signal.SIGWINCH)
                screen.until(lambda: b'AllowedOrigins' in screen.output, 20)
                screen.send(b'\x1b')
                screen.finish()
                print(
                    json.dumps(
                        {
                            'language': language,
                            'providers': True,
                            'quotedPublication': True,
                            'readPinnedRevision': True,
                            'terminalRestored': True,
                        }
                    ),
                    flush=True,
                )
            except Exception:
                print(
                    re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', screen.output.decode(errors='replace'))[-12000:], flush=True
                )
                raise
            finally:
                screen.close()
