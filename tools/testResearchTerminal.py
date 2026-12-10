#!/usr/bin/env python3
"""Exercise translated research controls in a real PTY with isolated local Hosts."""

import argparse, json, os, re, signal, sqlite3, tempfile
from pathlib import Path
from ptyTerminal import Screen

p = argparse.ArgumentParser(description=__doc__)
p.add_argument('--binary', type=Path, required=True)
a = p.parse_args()
for language in ('en', 'zh-Hans', 'la'):
    with tempfile.TemporaryDirectory(prefix='armillary-research-tui-') as tmp:
        root = Path(tmp)
        host = root / 'host.json'
        scope = root / 'scope with spaces.json'
        host.write_text(
            json.dumps(
                dict(
                    dataDir=str(root / 'data'),
                    workspaces={'work': str(root)},
                    researchEgress={'lan': {'mode': 'direct'}},
                )
            )
        )
        scope.write_text(
            json.dumps(
                dict(
                    id='terminal-research-scope',
                    revision=1,
                    publicWeb=False,
                    allowedOrigins=['http://127.0.0.1:9999'],
                    allowedPorts=[9999],
                    egressRef='lan',
                    maxRedirects=2,
                    timeoutMs=1000,
                    maxWireBytes=4096,
                    maxDecodedBytes=8192,
                    maxTextBytes=4096,
                )
            )
        )
        env = {
            **os.environ,
            'TERM': 'xterm-256color',
            'XDG_CONFIG_HOME': str(root / 'config'),
            'XDG_STATE_HOME': str(root / 'state'),
        }
        screen = Screen([str(a.binary.resolve()), '--local', str(host), '--lang', language, 'session', 'open'], env)
        try:
            screen.until(lambda: screen.shows('F2'), 20)
            screen.send(b'\x1b')
            screen.paste('/research providers')
            screen.drain(0.6)
            screen.send(b'\x13')
            screen.until(lambda: b'searxng' in screen.output, 20)
            screen.send(b'\x1b')
            screen.paste(f'/config publish researchScopes --file "{scope}"')
            screen.drain(0.6)
            screen.send(b'\x13')

            def published():
                with sqlite3.connect(root / 'data' / 'armillarium.sqlite3') as db:
                    return (
                        db.execute(
                            "SELECT COUNT(*) FROM configs WHERE kind='researchScopes' AND id='terminal-research-scope' AND revision=1"
                        ).fetchone()[0]
                        == 1
                    )

            screen.until(published, 20)
            screen.resize(112, 35)
            screen.process.send_signal(signal.SIGWINCH)
            screen.until(lambda: b'terminal-research-scope' in screen.output, 20)
            screen.send(b'\x1b')
            screen.output.clear()
            screen.paste('/config get researchScopes terminal-research-scope --revision 1')
            screen.drain(0.6)
            screen.send(b'\x13')
            screen.resize(110, 35)
            screen.process.send_signal(signal.SIGWINCH)
            screen.until(lambda: b'allowedOrigins' in screen.output, 20)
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
            print(re.sub(r'\x1b\[[0-?]*[ -/]*[@-~]', '', screen.output.decode(errors='replace'))[-12000:], flush=True)
            raise
        finally:
            screen.close()
