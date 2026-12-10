#!/usr/bin/env python3
"""PTY acceptance of the terminal workbench: live panes, attention jumps, settled tabs and the saved layout."""

import argparse, http.server, json, os, socket, sqlite3, subprocess, tempfile, threading, time, urllib.request, uuid
from pathlib import Path
import serverKey

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('--binary', type=Path, default=Path(__file__).resolve().parents[1] / 'target/debug/armillary')
parser.add_argument('--serverBinary', type=Path)
parser.add_argument('--evidence', type=Path)
args = parser.parse_args()
binary = args.binary.resolve()
requests = []
slow = threading.Event()
release_slow = threading.Event()
approval_requested = threading.Event()
release_approval = threading.Event()


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append(body)
        last = body['messages'][-1]
        if last['content'] == 'delayed approval':
            approval_requested.set()
            release_approval.wait(30)
        if last['content'] == 'slow':
            slow.set()
            release_slow.wait(30)
        if last['role'] == 'tool':
            delta = {'content': last['content']}
            finish = 'stop'
        elif last['content'] == 'slow':
            delta = {'content': 'finished'}
            finish = 'stop'
        else:
            delta = {
                'tool_calls': [
                    {
                        'index': 0,
                        'id': 'read-' + uuid.uuid4().hex,
                        'type': 'function',
                        'function': {'name': 'Read', 'arguments': '{"path":"value.txt"}'},
                    }
                ]
            }
            finish = 'tool_calls'
        stream = (
            'data: '
            + json.dumps({'choices': [{'index': 0, 'delta': delta, 'finish_reason': finish}]})
            + '\n\ndata: [DONE]\n\n'
        )
        try:
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(stream.encode())
        except (BrokenPipeError, ConnectionResetError):
            pass


server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=server.serve_forever, daemon=True).start()
from ptyTerminal import Screen

results = []
try:
    for mode in ['local'] + (['remote'] if args.serverBinary else []):
        slow.clear()
        release_slow.clear()
        with tempfile.TemporaryDirectory(prefix='armillary-workbench-') as temp:
            root = Path(temp)
            workspace = root / 'work'
            workspace.mkdir()
            proof = 'terminal-proof-' + uuid.uuid4().hex
            (workspace / 'value.txt').write_text(proof)
            env = {
                **os.environ,
                'XDG_CONFIG_HOME': str(root / 'settings'),
                'XDG_STATE_HOME': str(root / 'state'),
                'TERM': 'xterm-256color',
            }
            config = {
                'dataDir': str(root / 'data'),
                'workspaces': {'work': str(workspace)},
                'secrets': {},
                'workers': [],
                'readDescription': 'Read workspace text',
            }
            host = None
            screens = []
            try:
                if mode == 'local':
                    cfg = root / 'host.json'
                    cfg.write_text(json.dumps(config))
                    base = [str(binary), '--local', str(cfg)]
                else:
                    with socket.socket() as sock:
                        sock.bind(('127.0.0.1', 0))
                        port = sock.getsockname()[1]
                    token = root / 'token'
                    config.update(
                        bind=f'127.0.0.1:{port}',
                        allowLan=False,
                        browserKeyFile=str(root / 'browser.key'),
                        allowedOrigins=[],
                    )
                    cfg = root / 'server.json'
                    cfg.write_text(json.dumps(config))
                    log = (root / 'server.log').open('w')
                    serverKey.issue(args.serverBinary, cfg, token)
                    host = subprocess.Popen(
                        [str(args.serverBinary), 'serve', '--config', str(cfg)], stdout=log, stderr=log
                    )
                    base = [str(binary), '--server', f'http://127.0.0.1:{port}', '--keyFile', str(token)]
                    for _ in range(300):
                        if host.poll() is not None:
                            raise AssertionError((root / 'server.log').read_text())
                        try:
                            request = urllib.request.Request(
                                f'http://127.0.0.1:{port}/api/v2/health',
                                headers={'Authorization': 'Bearer ' + token.read_text(), 'Armillary-Protocol': '2.0'},
                            )
                            with urllib.request.urlopen(request, timeout=1) as response:
                                assert json.load(response)['storageReady']
                                break
                        except OSError:
                            time.sleep(0.05)
                    else:
                        raise AssertionError('Server readiness timeout')

                def invoke(*command):
                    output = subprocess.run(
                        base + ['--json'] + list(command), env=env, capture_output=True, text=True, timeout=10
                    )
                    assert output.returncode == 0, output.stdout + output.stderr
                    return json.loads(output.stdout)

                def publish(kind, body):
                    path = root / (kind + '.json')
                    path.write_text(json.dumps(body))
                    invoke('config', 'publish', kind, '--file', str(path))

                publish(
                    'instances',
                    {
                        'id': 'local',
                        'revision': 1,
                        'driver': 'vLLM',
                        'endpoint': f'http://127.0.0.1:{server.server_port}',
                        'resourceGroup': 'fixture',
                        'maxConcurrency': 2,
                        'parameters': {'contextMeter': 'utf8Estimate'},
                    },
                )
                publish(
                    'bindings',
                    {
                        'id': 'brain',
                        'revision': 1,
                        'instance': {'id': 'local', 'revision': 1},
                        'providerModel': 'fixture',
                        'contextTokens': 32768,
                        'maxOutputTokens': 1024,
                        'capabilities': ['chat'],
                        'parameters': {},
                        'recipe': {'version': '1', 'profile': 'agent'},
                    },
                )
                for recipe in ['approval', 'reviewer']:
                    publish(
                        'recipes',
                        {
                            'id': recipe,
                            'revision': 1,
                            'modelBinding': {'id': 'brain', 'revision': 1},
                            'prompts': {'system': {'mode': 'none'}},
                            'permissions': {'allowedTools': ['Read'], 'requireApproval': ['Read']},
                            'budget': {'maxTurns': 4, 'maxOutputTokens': 4096, 'timeoutSeconds': 60},
                        },
                    )
                sid = invoke('session', 'create', '--recipe', 'approval', '--workspace', 'work')['id']

                def state(session=sid):
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        return db.execute(
                            'select state from runs where sessionId=? order by createdAt desc', (session,)
                        ).fetchall()

                def stored(session=sid):
                    for path in (root / 'state/armillary/terminal').glob('*.json'):
                        value = json.loads(path.read_text())
                        if value['session'] == session:
                            return value['draft']
                    return {'text': ''}

                sidB = invoke('session', 'create', '--recipe', 'reviewer', '--workspace', 'work')['id']

                def layout():
                    paths = list((root / 'state/armillary/terminal/workbench').glob('*.json'))
                    return json.loads(paths[0].read_text()) if len(paths) == 1 else None

                def panes(saved):
                    for space in saved['spaces']:
                        for tab in space['tabs']:
                            for view in tab['views'].values():
                                yield tab, view

                def screen(language, *session):
                    s = Screen(base + ['--lang', language, 'session', 'open', *session], env)
                    screens.append(s)
                    s.drain(0.5)
                    return s

                def prefix(key):
                    s.send(b'\x02')
                    s.send(key)
                    s.drain(0.2)

                def ui_command(text):
                    s.send(b'\x15')
                    s.paste(text, shown=text)
                    s.send(b'\r')
                    s.drain(0.2)

                def send(text, session):
                    s.send(b'\x15')
                    s.paste(text)
                    s.until(lambda: stored(session)['text'] == text)
                    s.drain(0.3)
                    s.send(b'\x13')

                def approve(session):
                    start = len(s.output)
                    s.until(lambda: state(session)[:1] == [('awaitingPermission',)])
                    s.send(b'\x1b[17~')
                    s.until(lambda: s.shows('value.txt', start))
                    s.send('a')
                    s.until(lambda: state(session)[:1] == [('completed',)])

                # Two panes side by side, each showing its own Session.
                s = screen('en', sid)
                s.until(lambda: ('Enter Message · ' + sid[:8]) in s.screen())

                def idle_layout():
                    rows = s.screen().splitlines()
                    return sum(row.count('Ready') for row in rows) == 1 and any(
                        '└' in before and 'Enter Message' in after for before, after in zip(rows, rows[1:])
                    )

                s.until(idle_layout)
                rows = s.screen().splitlines()
                assert any('Session · ' in row and 'Attention' in row and row.count('┌') == 2 for row in rows)
                assert any(row.count('└') == 2 for row in rows)
                theme_file = root / 'state/armillary/terminal/preferences/theme.json'
                ui_command('/theme')
                s.until(lambda: 'Tokyo Night' in s.screen())
                s.send(b'\x1b[B')
                s.send(b'\x1b')
                s.until(lambda: 'Tokyo Night' not in s.screen())
                assert not theme_file.exists()
                s.paste('draft during preview', shown='draft during preview')
                s.send(b'\x1bOR')
                s.send('theme')
                s.send(b'\r')
                s.until(lambda: 'Tokyo Night' in s.screen())
                s.send(b'\x1b[B' * 2)
                s.send(b'\r')
                s.until(lambda: theme_file.exists() and json.loads(theme_file.read_text()) == 'nord')
                assert stored()['text'] == 'draft during preview'
                ui_command('/session context')
                s.until(lambda: 'No request has been measured' in s.screen())
                s.send(b'\x1b')
                prefix('%')
                s.until(lambda: layout() and len(list(panes(layout()))) == 2)
                ui_command('/session select ' + sidB)
                s.until(lambda: layout() and {v.get('session') for _, v in panes(layout())} == {sid, sidB})
                send('slow', sidB)
                s.until(slow.is_set)
                s.until(lambda: '▏ slow' in s.screen())
                # Focus moves to the left pane; the right one goes on showing its Run.
                prefix(b'h')
                s.paste('left')
                s.until(lambda: stored(sid)['text'] == 'left')
                s.send(b'\x15')
                release_slow.set()
                s.until(lambda: state(sidB) == [('completed',)])
                s.until(lambda: 'finished' in s.screen() and 'reviewer@1' in s.screen())
                # The outcome joins the attention list.
                s.until(lambda: 'Completed' in s.screen())
                assert stored(sid)['text'] == ''

                # An approval in the sidebar jumps back to the pane showing its Session.
                send('go', sid)
                s.until(lambda: state(sid)[:1] == [('awaitingPermission',)])
                first = layout()['spaces'][0]['tabs'][0]['id']
                prefix('c')
                s.until(lambda: len(layout()['spaces'][0]['tabs']) == 2)
                prefix('a')
                s.send(b'\r')
                s.until(lambda: layout()['spaces'][0]['active'] == first)
                approve(sid)
                s.until(lambda: s.shows(proof))
                s.until(lambda: 'approval@1' in s.screen())
                assert 'reserved output' not in s.screen()
                s.send(b'\x1bOR')
                s.send('context')
                s.send(b'\r')
                s.until(lambda: 'UTF-8' in s.screen() and '32768' in s.screen() and 'Context Usage' in s.screen())
                s.send(b'\x1b')

                # A settled tab comes back when its Session needs the person.
                approval_requested.clear()
                release_approval.clear()
                send('delayed approval', sid)
                s.until(approval_requested.is_set)
                prefix('z')
                s.until(lambda: layout()['spaces'][0]['tabs'][0]['settled'] is not None)
                assert layout()['spaces'][0]['active'] != first
                release_approval.set()
                s.until(lambda: layout()['spaces'][0]['tabs'][0]['settled'] is None)
                approve(sid)
                s.finish()
                saved = layout()
                if args.evidence:
                    args.evidence.mkdir(parents=True, exist_ok=True)
                    (args.evidence / (mode + '-workbench.ansi')).write_bytes(s.output)

                # Opening without a Session restores the layout and shows the lobby in the focused pane.
                active_space = next(space for space in saved['spaces'] if space['id'] == saved['active'])
                active_tab = next(tab for tab in active_space['tabs'] if tab['id'] == active_space['active'])
                active_tab['views'][str(active_tab['focus'])] = {'kind': 'attention'}
                s = screen('zh-Hans')
                s.until(lambda: s.shows('会话动态'))
                s.drain(0.5)
                s.finish()
                assert layout() == saved, (layout(), saved)

                # An unreadable layout is reported and an empty workbench opens.
                path = next((root / 'state/armillary/terminal/workbench').glob('*.json'))
                path.write_text('{"version":1,"spaces":[')
                s = screen('la')
                s.until(lambda: s.shows('terminal.layout'))
                s.finish()
                assert len(layout()['spaces']) == 1 and len(list(panes(layout()))) == 1
                results.append(
                    {
                        'mode': mode,
                        'passed': True,
                        'liveSidePanes': True,
                        'outcomeListed': True,
                        'sidebarJump': True,
                        'settledRecall': True,
                        'layoutRestored': True,
                        'corruptLayoutReported': True,
                    }
                )
            except Exception:
                if args.evidence and screens:
                    args.evidence.mkdir(parents=True, exist_ok=True)
                    (args.evidence / (mode + '-failure.txt')).write_text(screens[-1].screen())
                    (args.evidence / (mode + '-failure.ansi')).write_bytes(screens[-1].output)
                raise
            finally:
                release_slow.set()
                release_approval.set()
                for s in screens:
                    s.close()
                if host:
                    host.terminate()
                    host.wait(timeout=10)
                    log.close()
finally:
    release_slow.set()
    server.shutdown()
    server.server_close()
if args.evidence:
    (args.evidence / 'workbench-acceptance.json').write_text(json.dumps(results, ensure_ascii=False, indent=2) + '\n')
print(json.dumps(results, ensure_ascii=False, indent=2))
