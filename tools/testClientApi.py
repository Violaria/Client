#!/usr/bin/env python3
"""Client API through the CLI against a real Armillarium: keys, scopes, model calls and one-shot Recipe runs."""

import argparse
import http.server
import json
import os
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import uuid
from pathlib import Path

from ptyTerminal import Screen
import serverKey

parser = argparse.ArgumentParser()
parser.add_argument('--binary', type=Path, default=Path(__file__).resolve().parents[1] / 'target/debug/armillary')
parser.add_argument('--serverBinary', type=Path, required=True)
parser.add_argument('--evidence', type=Path)
args = parser.parse_args()
requests = []


class Model(http.server.BaseHTTPRequestHandler):
    """A chat endpoint that answers `pong:` and the last user text in two streamed pieces."""

    def log_message(self, *_):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        requests.append(body)
        if any(item.get('content') == 'exercise project tools' for item in body['messages']):
            actions = [
                ('Read', {'path': 'sample.txt'}),
                ('Edit', {'path': 'sample.txt', 'oldText': 'before', 'newText': 'after'}),
                ('Bash', {'command': 'printf local-shell'}),
                ('TerminalCapture', {}),
                ('Bash', {'command': 'touch denied'}),
                ('SendUserFile', {'path': 'sample.txt'}),
                ('CtxInspect', {}),
                ('ListPeers', {}),
                ('Sleep', {'seconds': 1}),
            ]
            results = [item for item in body['messages'] if item['role'] == 'tool']
            if len(results) < len(actions):
                name, arguments = actions[len(results)]
                delta = {
                    'tool_calls': [
                        {
                            'index': 0,
                            'id': 'step-' + str(len(results)),
                            'type': 'function',
                            'function': {'name': name, 'arguments': json.dumps(arguments)},
                        }
                    ]
                }
                finish = 'tool_calls'
            else:
                delta, finish = {'content': '**Project done**'}, 'stop'
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            choice = {'index': 0, 'delta': delta, 'finish_reason': finish}
            self.wfile.write(('data: ' + json.dumps({'choices': [choice]}) + '\n\ndata: [DONE]\n\n').encode())
            return
        last = dict(body['messages'][-1])
        # A message of several texts arrives as a list of parts.
        if not isinstance(last['content'], str):
            last['content'] = json.dumps(last['content'])
        if last['content'] == 'break now':
            self.send_error(500)
            return
        if last['content'] == 'think long':
            time.sleep(4)
        asked = {
            'wait here': ('Sleep', {'seconds': 600}),
            'find needle': ('Grep', {'pattern': 'needle'}),
            'write it': ('Write', {'path': 'made.txt', 'content': 'made\n'}),
            'run auto': ('Bash', {'command': 'printf auto-shell'}),
            'run risky': ('Bash', {'command': 'touch risky'}),
            'choose': (
                'AskUserQuestion',
                {'questions': [{'question': 'Which?', 'options': [{'label': 'Alpha'}, {'label': 'Beta'}]}]},
            ),
        }
        if last['content'] in asked:
            name, arguments = asked[last['content']]
            function = {'name': name, 'arguments': json.dumps(arguments)}
            delta = {'tool_calls': [{'index': 0, 'id': uuid.uuid4().hex, 'type': 'function', 'function': function}]}
            choice = {'index': 0, 'delta': delta, 'finish_reason': 'tool_calls'}
            self.send_response(200)
            self.send_header('Content-Type', 'text/event-stream')
            self.end_headers()
            self.wfile.write(('data: ' + json.dumps({'choices': [choice]}) + '\n\ndata: [DONE]\n\n').encode())
            return
        text = 'pong:' + last['content']
        if 'You judge the next action' in str(body['messages'][0]['content']):
            allowed = 'printf auto-shell' in json.dumps(json.loads(last['content'])['action'])
            text = json.dumps({'allow': allowed, 'reason': 'judged'})
        chunks = [text[: len(text) // 2], text[len(text) // 2 :]]
        stream = ''.join(
            'data: '
            + json.dumps({'choices': [{'index': 0, 'delta': {'content': chunk}, 'finish_reason': None}]})
            + '\n\n'
            for chunk in chunks
        )
        stream += 'data: ' + json.dumps({'choices': [{'index': 0, 'delta': {}, 'finish_reason': 'stop'}]}) + '\n\n'
        stream += 'data: ' + json.dumps({'choices': [], 'usage': {'prompt_tokens': 8, 'completion_tokens': 4}})
        stream += '\n\ndata: [DONE]\n\n'
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        # SSE deltas are live-only. Keep the fixture call open while the CLI subscribes.
        if text == 'pong:json':
            time.sleep(0.3)
        self.wfile.write(stream.encode())


model = http.server.ThreadingHTTPServer(('127.0.0.1', 0), Model)
threading.Thread(target=model.serve_forever, daemon=True).start()
report = {}
try:
    with tempfile.TemporaryDirectory(prefix='armillary-client-api-') as temp:
        root = Path(temp)
        work = root / 'work'
        work.mkdir()
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        url = f'http://127.0.0.1:{port}'
        cfg = root / 'server.json'
        cfg.write_text(
            json.dumps(
                {
                    'bind': f'127.0.0.1:{port}',
                    'allowLan': False,
                    'browserKeyFile': str(root / 'browser.key'),
                    'allowedOrigins': [],
                    'dataDir': str(root / 'data'),
                    'workspaces': {'work': str(work)},
                }
            )
        )
        cfg.chmod(0o600)
        ownerKey = root / 'owner.key'
        serverKey.issue(args.serverBinary.resolve(), cfg, ownerKey)
        log = (root / 'server.log').open('w')
        server = subprocess.Popen(
            [str(args.serverBinary.resolve()), 'serve', '--config', str(cfg)], stdout=log, stderr=log
        )
        try:
            for _ in range(300):
                if server.poll() is not None:
                    raise AssertionError((root / 'server.log').read_text())
                try:
                    ready = urllib.request.Request(
                        url + '/api/v2/health',
                        headers={
                            'Authorization': 'Bearer ' + ownerKey.read_text().strip(),
                            'Armillary-Protocol': '2.0',
                        },
                    )
                    with urllib.request.urlopen(ready, timeout=1) as response:
                        assert json.load(response)['storageReady']
                        break
                except OSError:
                    time.sleep(0.05)
            else:
                raise AssertionError('Server readiness timeout')

            def run(home, *command, key=None, stdin=None, check=True):
                """Runs the CLI with its own configuration home; `key` names a key file, else the stored key is used."""
                env = {
                    **os.environ,
                    'XDG_CONFIG_HOME': str(root / home / 'config'),
                    'XDG_STATE_HOME': str(root / home / 'state'),
                    'NO_PROXY': '127.0.0.1,localhost',
                    'no_proxy': '127.0.0.1,localhost',
                }
                line = [str(args.binary.resolve()), '--server', url, '--lang', 'en']
                if key:
                    line += ['--keyFile', str(key)]
                result = subprocess.run(
                    line + list(command), env=env, input=stdin, capture_output=True, text=True, timeout=60
                )
                if check:
                    assert result.returncode == 0, result.stdout + result.stderr
                return result

            def owner(*command):
                return json.loads(run('owner', '--json', *command, key=ownerKey).stdout)

            def fault(result):
                assert result.returncode != 0, result.stdout
                return json.loads(result.stdout)['error']['code']

            def publish(kind, body):
                path = root / 'configuration.json'
                path.write_text(json.dumps(body))
                owner('config', 'publish', kind, '--file', str(path))

            def gateway(kind, body):
                path = root / 'gateway.json'
                path.write_text(json.dumps(body))
                owner('config', 'publish', kind, '--file', str(path))

            publish(
                'instances',
                {
                    'id': 'local',
                    'revision': 1,
                    'driver': 'vLLM',
                    'endpoint': f'http://127.0.0.1:{model.server_port}',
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
                    'maxOutputTokens': 512,
                    'capabilities': ['chat'],
                    'parameters': {'top_k': 17},
                    'recipe': {
                        'version': '1',
                        'profile': 'agent',
                        'controls': {
                            'topK': {'kind': 'integer', 'minimum': 1, 'maximum': 100, 'default': 17, 'path': '/top_k'}
                        },
                    },
                },
            )
            publish(
                'recipes',
                {
                    'id': 'agent',
                    'revision': 1,
                    'modelBinding': {'id': 'brain', 'revision': 1},
                    'prompts': {'system': {'mode': 'none'}},
                    'permissions': {'allowedTools': [], 'requireApproval': []},
                    'budget': {'maxTurns': 2, 'maxOutputTokens': 1024, 'timeoutSeconds': 60},
                },
            )
            gateway(
                'policies',
                {
                    'id': 'p',
                    'revision': 1,
                    'maximumLocality': 'local',
                    'retry': {'maxAttempts': 1, 'allowFallback': False},
                    'maxQueueMs': 1000,
                    'maxQueued': 16,
                },
            )
            gateway(
                'instancePolicies',
                {
                    'id': 'local',
                    'revision': 1,
                    'instance': {'id': 'local', 'revision': 1},
                    'enabled': True,
                    'locality': 'local',
                },
            )
            gateway(
                'routes',
                {
                    'id': 'pool',
                    'revision': 1,
                    'enabled': True,
                    'aliases': [],
                    'strategy': 'priority',
                    'policy': {'id': 'p', 'revision': 1},
                    'requirements': {'capabilities': ['chat'], 'profiles': ['agent'], 'continuationFormats': []},
                    'candidates': [
                        {
                            'id': 'brain',
                            'target': {'kind': 'model', 'reference': {'id': 'brain', 'revision': 1}},
                            'priority': 0,
                            'weight': 1,
                        }
                    ],
                },
            )
            assert owner('auth', 'whoami')['principal']['id'] == 'owner'

            # A principal that may call one model, and a key for it.
            owner(
                'principal',
                'create',
                'reader',
                '--name',
                'Reader',
                '--scope',
                'models:read',
                '--scope',
                'calls:read',
                '--scope',
                'calls:write',
                '--models',
                'pool',
            )
            issued = owner('key', 'create', 'reader', '--name', 'laptop')
            secret = issued['secret']
            assert secret.startswith('arm_sk_')
            # The key is kept only once the server accepts it.
            assert fault(
                run('reader', '--json', 'auth', 'login', '--stdin', stdin='arm_sk_wrong\n', check=False)
            ).startswith('auth.')
            stored = root / 'reader/config/armillary/key'
            assert not stored.exists()
            login = run('reader', 'auth', 'login', '--stdin', stdin=secret + '\n')
            assert 'reader' in login.stdout
            assert stat.S_IMODE(stored.stat().st_mode) == 0o600
            reader = lambda *command: run('reader', *command)  # noqa: E731
            saved = json.loads((root / 'reader/config/armillary/client.json').read_text())
            assert saved['server'] == url

            catalog = json.loads(reader('--json', 'model', 'list').stdout)
            assert [item['model'] for item in catalog['items']] == ['pool']
            assert catalog['items'][0]['controls']['topK']['default'] == 17
            # Run the actual project entry against this Host from a separate local workspace.
            project = root / 'project'
            project.mkdir()
            sample = project / 'sample.txt'
            sample.write_bytes(b'before\r\n')
            screen = Screen(
                [
                    str(args.binary.resolve()),
                    '--server',
                    url,
                    '--keyFile',
                    str(ownerKey),
                    '--lang',
                    'en',
                    'project',
                    'open',
                    '--model',
                    'pool',
                    '--message',
                    'exercise project tools',
                ],
                {
                    **os.environ,
                    'NO_PROXY': '127.0.0.1',
                    'no_proxy': '127.0.0.1',
                    'XDG_CONFIG_HOME': str(root / 'project-home'),
                    'XDG_STATE_HOME': str(root / 'project-state'),
                },
                cwd=project,
            )
            try:
                for number, answer in enumerate(('y', 'y', 'n', 'y'), start=1):
                    screen.until(lambda: screen.output.count(b'Enter y to confirm') >= number)
                    screen.send(answer + '\n')
                screen.until(lambda: screen.process.poll() is not None)
                assert screen.process.returncode == 0 and screen.shows('Project done'), screen.output
                assert sample.read_bytes() == b'after\r\n' and not (project / 'denied').exists()
                receipts = [
                    json.loads(path.read_text())
                    for path in (root / 'project-state/armillary/projectEffects').glob('*/receipt.json')
                ]
                assert sorted(r['status'] for r in receipts) == ['completed'] * 8 + ['denied']
                assert all(r.get('modelCall') and r.get('toolCall') and r.get('previewDigest') for r in receipts)
                results = [item['content'] for item in requests[-1]['messages'] if item['role'] == 'tool']
                assert len(results) == 9 and 'local-shell' in results[2] and 'local-shell' in results[3], results
                assert 'approval' in results[4].lower() and 'sha256' in results[5]
                assert 'pendingMessages' in results[6] and 'peers' in results[7] and 'elapsedSeconds' in results[8]
                received = list((root / 'project-state/armillary/receivedFiles').glob('*/sample.txt'))
                assert len(received) == 1 and received[0].read_bytes() == b'after\r\n'
            finally:
                screen.close()

            # An interrupted or failed turn ends alone; the conversation goes on with the completed ones.
            (project / '.gitignore').write_text('*.log\n')
            (project / 'kept.txt').write_text('needle\n')
            (project / 'ignored.log').write_text('needle\n')
            talk = Screen(
                [
                    str(args.binary.resolve()),
                    '--server',
                    url,
                    '--keyFile',
                    str(ownerKey),
                    '--lang',
                    'en',
                    'project',
                    'open',
                    '--model',
                    'pool',
                ],
                {
                    **os.environ,
                    'NO_PROXY': '127.0.0.1',
                    'no_proxy': '127.0.0.1',
                    'XDG_CONFIG_HOME': str(root / 'project-home'),
                    'XDG_STATE_HOME': str(root / 'project-state'),
                },
                cwd=project,
            )

            def prompted(times):
                talk.until(lambda: talk.output.count(b'Message (empty line to exit)>') >= times)

            def stopped(times):
                talk.process.send_signal(signal.SIGINT)
                talk.until(lambda: talk.output.count(b'The turn was stopped.') >= times)

            try:
                prompted(1)
                talk.send('first\n')
                prompted(2)
                assert talk.shows('pong:first')
                talk.send('wait here\n')
                talk.until(lambda: talk.output.count(b'Sleep') >= 1)
                stopped(1)
                prompted(3)
                talk.send('think long\n')
                talk.until(lambda: requests[-1]['messages'][-1]['content'] == 'think long')
                stopped(2)
                prompted(4)
                assert 'cancelled' in {call['status'] for call in owner('call', 'list')['items']}
                talk.send('break now\n')
                prompted(5)
                assert '✗'.encode() in talk.output, talk.output
                talk.send('find needle\n')
                prompted(6)
                assert talk.shows('kept.txt') and not talk.shows('ignored.log'), talk.output
                asked = [item['content'] for item in requests[-1]['messages'] if item['role'] == 'user']
                assert asked == ['first', 'find needle'], asked
                assert 'Project directory: ' + str(project) in requests[-1]['messages'][0]['content']

                def say(line, prompts, *answers):
                    talk.send(line + '\n')
                    for question, reply in answers:
                        shown = talk.output.count(question.encode())
                        talk.until(lambda: talk.output.count(question.encode()) > shown or asking(question))
                        talk.send(reply + '\n')
                    prompted(prompts)

                def asking(question):
                    return talk.output.rstrip().endswith((question + '>').encode())

                approve = 'Approve this operation once? Enter y to confirm'
                say('/plan on', 7)
                say('write it', 8)
                assert talk.shows('Plan mode is on:') and not (project / 'made.txt').exists()
                say('/plan off', 9)
                say('/auto on', 10)
                say('run auto', 11)
                assert talk.shows('Approved by auto mode: judged') and talk.shows('auto-shell')
                say('run risky', 12, (approve, 'n'))
                assert talk.shows('Your approval is needed: judged') and not (project / 'risky').exists()
                say('/auto off', 13)
                say('choose', 14, ('Option number, or your own answer', '2'))
                assert talk.shows('"answer":"Beta"')
                say('write it', 15, (approve, 'y'))
                assert (project / 'made.txt').read_text() == 'made\n'
                say('/diff turns', 16)
                assert talk.shows('+ made')
                say('/rewind', 17)
                assert not (project / 'made.txt').exists()
                say('/btw what now', 18)
                assert 'side question' in requests[-1]['messages'][-1]['content']
                say('second', 19)
                assert all('side question' not in str(item['content']) for item in requests[-1]['messages'])
                say('/nonsense', 20)
                assert talk.shows('Unknown project command')
                say('/torch', 21)
                say('third', 22)
                assert 'Project observations' in str(requests[-1]['messages'][-1]['content'])
                assert '/torch' not in str(requests[-1]['messages'][-1]['content'])
                say('fourth', 23)
                assert 'Project observations' not in str(requests[-1]['messages'][-1]['content'])
                talk.process.send_signal(signal.SIGINT)
                talk.until(lambda: talk.process.poll() is not None)
                assert talk.process.returncode == 0
            finally:
                talk.close()

            def localCommand(message):
                return json.loads(run('owner', 'project', 'open', '--message', message, key=ownerKey).stdout)

            assert localCommand('/peers') == {'peers': []}
            assert localCommand('/context')['retainedTurns'] == 0
            assert localCommand('/force-snip 0')['after'] is None
            assert localCommand('/subscribe-pr list') == []
            assert localCommand('/buddy hatch Pip')['buddy']['name'] == 'Pip'
            assert localCommand('/buddy pet')['buddy']['pets'] == 1
            assert localCommand('/buddy mute')['buddy']['muted']
            assert localCommand('/buddy card')['buddy']['name'] == 'Pip'

            # The task list belongs to the directory; these commands contact no Host.
            def task(*command):
                return json.loads(run('tasks', '--json', 'task', *command).stdout)

            first = task('create', 'Write it', '--description', 'Carefully')[0]
            assert first['id'] == 1 and first['status'] == 'pending'
            assert task('update', '1', '--status', 'completed')[0]['status'] == 'completed'
            assert [item['subject'] for item in task('list')] == ['Write it']
            assert task('update', '1', '--status', 'deleted') == [] and task('list') == []
            rules = json.loads(run('tasks', 'autoMode', 'defaults').stdout)
            assert rules == json.loads(run('tasks', 'autoMode', 'config').stdout) and rules['softDeny']

            # A streamed call prints its output and sends the chosen control natively.
            called = reader('call', 'create', 'pool', 'hello', '--control', 'topK=23', '--key', 'first')
            assert called.stdout.strip() == 'pong:hello', called.stdout
            assert requests[-1]['top_k'] == 23
            count = len(requests)
            # The same key returns the call it accepted without another inference.
            again = reader('call', 'create', 'pool', 'hello', '--control', 'topK=23', '--key', 'first')
            assert again.stdout.strip() == 'pong:hello'
            assert len(requests) == count
            events = [
                json.loads(line) for line in reader('--json', 'call', 'create', 'pool', 'json').stdout.splitlines()
            ]
            assert events[0]['kind'] == 'call.accepted' and events[-1]['kind'] == 'call.completed'
            assert any(event['kind'] == 'output.delta' for event in events)
            assert requests[-1]['top_k'] == 17
            calls = json.loads(reader('--json', 'call', 'list').stdout)['items']
            assert len(calls) == 2
            # Out of the key's scopes and grants.
            assert fault(run('reader', '--json', 'session', 'list', check=False)) == 'auth.scopeMissing'
            assert fault(
                run('reader', '--json', 'call', 'create', 'pool', 'x', '--control', 'topK=500', check=False)
            ) == ('controls.invalid')
            # The owner's own calls are its own.
            assert all(call['id'] not in {item['id'] for item in calls} for call in owner('call', 'list')['items'])

            # A one-shot Recipe run closes its Session after the Run.
            ran = run('owner', 'recipe', 'run', 'agent', 'ping', '--workspace', 'work', key=ownerKey)
            assert 'pong:ping' in ran.stdout, ran.stdout + ran.stderr
            closed = [session for session in owner('session', 'list') if session['lifetime'] == 'run']
            assert len(closed) == 1

            parent = owner('session', 'create', '--recipe', 'agent', '--workspace', 'work')['id']
            workflows = run('owner', 'project', 'open', '--session', parent, '--message', '/workflows', key=ownerKey)
            assert json.loads(workflows.stdout)['workflows'] == []
            unbound = run('owner', 'project', 'open', '--message', '/workflows', key=ownerKey, check=False)
            assert unbound.returncode != 0 and '--session' in unbound.stderr
            terminal = Screen(
                [
                    str(args.binary.resolve()),
                    '--server',
                    url,
                    '--keyFile',
                    str(ownerKey),
                    '--lang',
                    'en',
                    'session',
                    'open',
                    parent,
                ],
                {
                    **os.environ,
                    'NO_PROXY': '127.0.0.1',
                    'no_proxy': '127.0.0.1',
                    'XDG_CONFIG_HOME': str(root / 'fork-config'),
                    'XDG_STATE_HOME': str(root / 'fork-state'),
                },
            )
            try:
                terminal.until(lambda: terminal.shows(parent[:8]))
                terminal.paste('fork parent')
                terminal.drain(0.5)
                terminal.send(bytes([19]))
                terminal.until(lambda: terminal.shows('pong:fork parent'))
                terminal.paste('/fork child task')
                terminal.drain(0.5)
                terminal.send(bytes([19]))
                terminal.until(lambda: 'Background session' in terminal.screen())
                children = [s['id'] for s in owner('session', 'list') if s['id'] not in (parent, closed[0]['id'])]
                assert len(children) == 1, children

                def childCompleted():
                    page = owner('session', 'history', children[0])
                    return any(i['preview'] == 'pong:child task' for i in page['items'])

                try:
                    terminal.until(childCompleted)
                except Exception:
                    print(json.dumps(owner('session', 'get', children[0]), ensure_ascii=False)[:6000], file=sys.stderr)
                    raise
                parentHistory = owner('session', 'history', parent)
                assert all('child task' not in i['preview'] for i in parentHistory['items'])
            finally:
                terminal.close()

            # Import the existing recipe, save by stable name and select a Unicode branch over HTTP.
            base = owner('config', 'get', 'recipes', 'agent')
            rootRecipe = {key: value for key, value in base.items() if key not in ('id', 'revision')}
            family = {'id': 'agent', 'root': rootRecipe, 'branches': {'编程': {}}, 'legacyBranches': {'1': ''}}
            familyFile = root / 'family.json'
            familyFile.write_text(json.dumps(family))
            first = owner('recipe', 'save', '--file', str(familyFile))
            assert owner('recipe', 'save', '--file', str(familyFile)) == first
            assert owner('recipe', 'get', 'agent@编程')['recipe']['id'] == 'agent@编程'
            created = owner('session', 'create', '--recipe', 'agent@编程', '--workspace', 'work')
            assert created['recipe']['id'] == 'agent@编程'
            family['branches']['编程'] = {'budget': {'maxTurns': 3}}
            familyFile.write_text(json.dumps(family))
            owner('recipe', 'save', '--file', str(familyFile))
            assert owner('recipe', 'get', 'agent@编程')['budget']['maxTurns'] == 3
            catalog = owner('recipe', 'list')['items']
            assert [item['recipe']['id'] for item in catalog] == ['agent@root', 'agent@编程']
            rootContract = owner('recipe', 'get', 'agent@root')
            assert rootContract == owner('recipe', 'get', 'agent')
            assert owner('config', 'get', 'recipes', 'agent@root') == owner('config', 'get', 'recipes', 'agent')
            for name in ('agent', 'agent@root'):
                session = owner('session', 'create', '--recipe', name, '--workspace', 'work')
                assert session['recipe'] == {'id': 'agent', 'revision': rootContract['recipe']['revision']}

            def runRoot(name):
                return owner(
                    'recipe', 'run', name, 'root check', '--workspace', 'work', '--key', 'root-replay', '--detach'
                )

            principal = owner(
                'principal',
                'create',
                'root-reader',
                '--name',
                'Root reader',
                '--scope',
                'recipes:read',
                '--recipes',
                'agent@root',
            )
            assert principal['access']['grants']['recipes']['ids'] == ['agent']
            issuedRoot = owner('key', 'create', 'root-reader', '--name', 'root', '--recipes', 'agent@root')
            rootKey = root / 'root-reader.key'
            rootKey.write_text(issuedRoot['secret'])
            rootKey.chmod(0o600)
            visible = json.loads(run('root-reader', '--json', 'recipe', 'list', key=rootKey).stdout)
            assert [item['recipe']['id'] for item in visible['items']] == ['agent@root']
            assert (
                fault(run('root-reader', '--json', 'recipe', 'get', 'agent@编程', key=rootKey, check=False))
                == 'recipe.notFound'
            )
            firstRun = runRoot('agent@root')
            assert runRoot('agent')['run']['id'] == firstRun['run']['id']

            # Revoking the key ends it at once.
            owner('key', 'revoke', 'reader', issued['key']['keyId'])
            assert fault(run('reader', '--json', 'model', 'list', check=False)) == 'auth.keyRevoked'
            reader('auth', 'logout')
            assert not stored.exists()
            report = {
                'loginStoresAcceptedKeyOnly': True,
                'scopedCatalog': True,
                'localProjectReadEditShellAndDenial': True,
                'localTurnInterruptionAndRecovery': True,
                'localCommandsAndCompanion': True,
                'hostWorkflowScopeAndBackgroundFork': True,
                'streamedCallWithControls': True,
                'idempotentCall': True,
                'scopeRefused': True,
                'oneShotRecipeRun': True,
                'namedRecipeBranches': True,
                'revocationImmediate': True,
            }
        finally:
            server.terminate()
            server.wait(timeout=10)
            log.close()
finally:
    model.shutdown()
print(json.dumps(report, indent=2))
if args.evidence:
    args.evidence.mkdir(parents=True, exist_ok=True)
    (args.evidence / 'clientApi.json').write_text(json.dumps(report, indent=2))
