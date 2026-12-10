#!/usr/bin/env python3
"""PTY acceptance with a loopback model; optional real HTTP Host executable."""

import argparse, hashlib, fcntl, http.server, json, os, pty, select, signal, socket, sqlite3, struct, subprocess, tempfile, termios, threading, time, urllib.request, uuid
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


class Model(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append(body)
        last = body['messages'][-1]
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
        with tempfile.TemporaryDirectory(prefix='armillary-tui-') as temp:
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
                publish(
                    'recipes',
                    {
                        'id': 'approval',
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

                def screen(language='en', session=sid):
                    s = Screen(base + ['--lang', language, 'session', 'open', session], env)
                    screens.append(s)
                    s.until(lambda: session.encode() in s.output)
                    s.drain(0.3)
                    return s

                # Unicode paste and a send key in the same batch must not dispatch.
                s = screen('zh-Hans')
                # Both Unix backspace bytes and enhanced modified Enter pass through the real reader.
                s.send(b'abc\x08\x7f')
                s.until(lambda: stored()['text'] == 'a')
                s.send(b'\x1b[13;2u')
                s.send(b'\x1b[13;5u')
                s.send(b'\x1b[20~')
                s.until(lambda: stored()['text'] == 'a\n\n\n')
                s.send(b'\x03')
                assert stored()['text'] == 'a\n\n\n' and not state()
                s.send(b'\x15')
                s.send(b'/')
                s.until(lambda: '/session list' in s.screen())
                s.send(b'\x15')
                s.paste('keep me', shown='keep me')
                s.send(b'\x1bOR')
                s.send('draft')
                s.send(b'\r')
                s.until(lambda: 'bindings' in s.screen() and 'instances' in s.screen())
                s.send(b'\r')
                s.until(lambda: 'brain@1' in s.screen())
                s.send(b'\r')
                s.until(lambda: 'v ' in s.screen() and 'brain' in s.screen())
                s.send(b'\x1b')
                s.until(lambda: 'brain@1' in s.screen())
                s.send(b'\x1b')
                s.send(b'\x1b')
                assert stored()['text'] == 'keep me'
                s.send(b'\x15')
                text = '中文 e\u0301 👨‍👩‍👧‍👦\n第二行'
                s.send(b'\x1b[200~' + text.encode() + b'\x1b[201~\r')
                s.drain(0.3)
                assert not state()
                s.until(lambda: stored()['text'] == text)
                # Undo/redo treats paste as one edit, Ctrl-U only clears, resize retains state.
                s.send(b'\x1a')
                s.until(lambda: stored()['text'] == '')
                s.send(b'\x19')
                s.until(lambda: stored()['text'] == text)
                s.resize(34, 16)
                s.process.send_signal(signal.SIGWINCH)
                s.drain()
                assert stored()['text'] == text
                s.resize(110, 35)
                s.process.send_signal(signal.SIGWINCH)
                s.drain()
                s.send(b'\x15')
                s.until(lambda: stored()['text'] == '')
                s.send(b'\x1a')
                s.until(lambda: stored()['text'] == text)
                s.send(b'\r')
                s.until(lambda: state() == [('awaitingPermission',)])
                # Keep an edited draft while the run is awaiting explicit approval.
                s.until(lambda: stored()['text'] == '')
                s.paste('不要清空的新草稿')
                s.send(b'\x1b[17~')
                s.until(lambda: b'value.txt' in s.output)
                assert proof.encode() not in s.output
                s.send(b'\x01\x04')
                assert state() == [('awaitingPermission',)]
                s.send('a')
                s.until(lambda: state() == [('completed',)])
                s.until(lambda: proof.encode() in s.output)
                assert stored()['text'] == '不要清空的新草稿'
                s.finish()
                assert stored()['text'] == '不要清空的新草稿'
                if args.evidence:
                    args.evidence.mkdir(parents=True, exist_ok=True)
                    (args.evidence / (mode + '-zh-Hans.ansi')).write_bytes(s.output)
                if mode == 'remote':
                    # Two real windows on one Host have independent lobby drafts.
                    lobby = Screen(base + ['--lang', 'en'], env)
                    second = Screen(base + ['--lang', 'en'], env)
                    screens.extend([lobby, second])
                    for pane in [lobby, second]:
                        pane.until(lambda: pane.shows('F2'))
                    lobby.paste('carry this draft', shown='carry this draft')
                    lobby.send(b'\r')
                    lobby.until(lambda: lobby.shows(sid[:8]))
                    lobby.send(b'\r')
                    lobby.until(lambda: stored()['text'] == '不要清空的新草稿\ncarry this draft')
                    assert state() == [('completed',)]
                    lobby.send(b'\x15')
                    lobby.paste('不要清空的新草稿')
                    lobby.finish()
                    second.finish()
                # Reload and history navigation preserve draft; help and locale have no model effects.
                count = len(requests)
                s = screen('la')
                assert stored()['text'] == '不要清空的新草稿'
                s.send(b'\x10')
                s.until(lambda: stored()['text'] == text)
                s.send(b'\x0e')
                s.until(lambda: stored()['text'] == '不要清空的新草稿')
                s.send(b'\x15')
                s.paste('/language set en')
                s.drain(0.25)
                s.send(b'\x13')
                s.send(b'\x1bOP')
                s.drain()
                assert s.shows('Shift+Enter')
                assert len(requests) == count
                s.send(b'\x1b')

                def ui_command(text):
                    s.send(b'\x15')
                    s.paste(text)
                    s.drain(0.25)
                    s.send(b'\x13')
                    s.drain(0.2)

                ui_command('/session create')
                s.until(lambda: '› approval@1' in s.screen())
                s.send(b'\r')
                s.until(lambda: '› work' in s.screen())
                s.send(b'\r')

                def session_rows():
                    with sqlite3.connect('file:' + str(root / 'data/armillarium.sqlite3') + '?mode=ro', uri=True) as db:
                        return db.execute('select id,state from sessions order by createdAt,id').fetchall()

                s.until(lambda: len(session_rows()) == 2)
                new_sid = session_rows()[-1][0]
                scope = next(
                    json.loads(p.read_text())['scope']
                    for p in (root / 'state/armillary/terminal').glob('*.json')
                    if json.loads(p.read_text())['session'] == sid
                )
                lock = (
                    root
                    / 'state/armillary/terminal'
                    / (hashlib.sha256((scope + '\0' + new_sid).encode()).hexdigest() + '.lock')
                )
                s.until(lock.exists)
                s.paste('second draft')
                s.until(lambda: stored(new_sid)['text'] == 'second draft')
                s.send(b'\x1bOQ')
                s.drain(0.2)
                s.send(b'\r')
                s.drain(0.3)
                s.paste('first draft')
                s.until(lambda: stored(sid)['text'] == 'first draft')
                assert stored(new_sid)['text'] == 'second draft'
                s.send(b'\x1bOQ')
                s.drain(0.2)
                s.send(b'\x1b[B')
                s.send(b'\r')
                s.drain(0.3)
                s.paste('!')
                s.until(lambda: stored(new_sid)['text'] == 'second draft!')
                ui_command('/session select ' + new_sid[:8])
                assert stored(new_sid)['text'] == ''
                ui_command('/session lst')
                assert stored(new_sid)['text'] == '/session lst' and not state(new_sid)
                ui_command('/session pause')
                s.until(lambda: dict(session_rows())[new_sid] == 'paused')
                ui_command('/session resume')
                s.until(lambda: dict(session_rows())[new_sid] == 'active')
                ui_command('/session close')
                assert dict(session_rows())[new_sid] == 'active'
                s.send(b'\x1b')
                assert dict(session_rows())[new_sid] == 'active'
                ui_command('/session close')
                s.send('y')
                s.until(lambda: dict(session_rows())[new_sid] == 'closed')
                s.finish(signal.SIGTERM)
                if args.evidence:
                    (args.evidence / (mode + '-la-en.ansi')).write_bytes(s.output)
                # Explicit cancellation and local/remote exit ownership.
                for action in ['cancel', 'exit']:
                    sid2 = invoke('session', 'create', '--recipe', 'approval', '--workspace', 'work')['id']
                    slow.clear()
                    release_slow.clear()
                    s = screen(session=sid2)
                    s.paste('slow')
                    s.drain(0.25)
                    s.send(b'\x13')
                    s.until(lambda: slow.is_set())
                    if action == 'cancel':
                        s.until(lambda: 'Running' in s.screen().splitlines()[0])
                        s.send(b'\x0b')
                        s.until(lambda: state(sid2) == [('cancelled',)])
                        s.finish()
                    else:
                        s.finish(signal.SIGTERM)
                        if mode == 'local':
                            assert state(sid2) == [('interrupted',)]
                        else:
                            assert state(sid2) == [('running',)]
                    release_slow.set()
                    if mode == 'remote' and action == 'exit':
                        for _ in range(80):
                            if state(sid2) == [('completed',)]:
                                break
                            time.sleep(0.05)
                        assert state(sid2) == [('completed',)]
                results.append(
                    {
                        'mode': mode,
                        'passed': True,
                        'unicodePaste': True,
                        'sameBatchSendSuppressed': True,
                        'plainEnterAndModifiedNewline': True,
                        'backspaceEncodings': ['08', '7f'],
                        'menuWithDraft': True,
                        'shortSessionId': True,
                        'modifiedApprovalIgnored': True,
                        'secondLobbyAndDraftTransfer': mode == 'remote',
                        'undoRedo': True,
                        'resize': True,
                        'privateDraftReload': True,
                        'approvalRead': True,
                        'history': True,
                        'languages': ['en', 'zh-Hans', 'la'],
                        'sessionSwitchDraftIsolation': True,
                        'createPauseResumeClose': True,
                        'cancelAndExitOwnership': True,
                        'terminalRestored': True,
                        'nativeIME': 'not tested by PTY',
                    }
                )
            except Exception:
                if args.evidence and screens:
                    args.evidence.mkdir(parents=True, exist_ok=True)
                    (args.evidence / (mode + '-failure.txt')).write_text(screens[-1].screen())
                raise
            finally:
                release_slow.set()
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
    (args.evidence / 'pty-acceptance.json').write_text(json.dumps(results, ensure_ascii=False, indent=2) + '\n')
print(json.dumps(results, ensure_ascii=False, indent=2))
