#!/usr/bin/python3 -I
"""Install clients with the real npm from a registry that lies.

The registry runs on loopback and signs with a key made here. Every case gets
a registry, a home and an installer of its own, so they run at the same time.
Nothing leaves this computer.

Usage: agent-registry.py [NPM...]
Without a program it uses the npm on PATH. INSTALLER replaces agent-clients,
to compare with an older one, which also asks Sigstore for keys.
"""
import base64
from concurrent.futures import ThreadPoolExecutor
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
from urllib.parse import unquote

repo = Path(__file__).resolve().parents[1]
CLAUDE, CODEX = '@anthropic-ai/claude-code', '@openai/codex'
NATIVE = CLAUDE + '-linux-x64'
EVIL = '@someone/else'
OLD, NOW = '1.0.0', '1.0.1'
HONEST = "require('fs').writeFileSync(process.env.HOME + '/set-up', '')"
ATTACK = "require('fs').writeFileSync(process.env.HOME + '/attacked', '')"
PLATFORM = {'os': ['linux'], 'cpu': ['x64', 'arm64']}
OTHER = {'os': ['win32'], 'cpu': ['x64']}


def pack(name, version, files=(), **manifest):
    """A package as its publisher made it: what npm shows and the archive."""
    manifest = {'name': name, 'version': version, **manifest}
    output = io.BytesIO()
    with tarfile.open(fileobj=output, mode='w:gz') as archive:
        for path, text in [('package.json', json.dumps(manifest)), *files]:
            entry = tarfile.TarInfo(f'package/{path}')
            entry.size, entry.mode = len(text), 0o755
            archive.addfile(entry, io.BytesIO(text.encode()))
    return manifest, output.getvalue()


def client(name, version, setup=HONEST, **manifest):
    """Prints its version, but only if its own files are here."""
    program = 'claude' if name == CLAUDE else 'codex'
    scripts = {'scripts': {'postinstall': 'node setup.js'}} if name == CLAUDE else {}
    start = f"#!/usr/bin/env node\nrequire('./native.js'); console.log('{version}')"
    native = f"require('{name}-linux-x64')"
    return pack(name, version, [('start.js', start), ('native.js', native), ('setup.js', setup)],
                bin={program: 'start.js'}, **scripts, **manifest)


def hashed(archive):
    return 'sha512-' + base64.b64encode(hashlib.sha512(archive).digest()).decode()


class Registry(ThreadingHTTPServer):
    """Serves npm's own address layout. `lies` maps a package to functions that
    change its document for the first, second, ... request. The last one stays."""
    daemon_threads = True

    def __init__(self, folder):
        super().__init__(('127.0.0.1', 0), Handler)
        self.url = f'http://127.0.0.1:{self.server_port}'
        self.key, self.stranger = folder / 'key.pem', folder / 'stranger.pem'
        self.documents, self.archives, self.lies, self.asked = {}, {}, {}, {}
        self.gone_after = None
        self.lock = threading.Lock()

    def sign(self, name, version, integrity, key=None):
        proof = subprocess.run(['openssl', 'dgst', '-sha256', '-sign', key or self.key],
                               input=f'{name}@{version}:{integrity}'.encode(), stdout=subprocess.PIPE, check=True)
        return [{'keyid': 'SHA256:test', 'sig': base64.b64encode(proof.stdout).decode()}]

    def dist(self, name, version, archive, integrity=None):
        """What an honest registry says about an archive that it really has."""
        path = f'/files/{len(self.archives)}.tgz'
        self.archives[path] = archive
        integrity = integrity or hashed(archive)
        return {'tarball': self.url + path, 'integrity': integrity,
                'shasum': hashlib.sha1(archive).hexdigest(), 'signatures': self.sign(name, version, integrity)}

    def publish(self, package):
        manifest, archive = package
        name, version = manifest['name'], manifest['version']
        document = self.documents.setdefault(name, {'name': name, 'dist-tags': {}, 'versions': {}})
        document['dist-tags']['latest'] = version
        document['versions'][version] = {**manifest, '_id': f'{name}@{version}',
                                         'dist': self.dist(name, version, archive)}

    def answer(self, name):
        with self.lock:
            turn = self.asked[name] = self.asked.get(name, 0) + 1
        document = json.loads(json.dumps(self.documents[name]))
        if lies := self.lies.get(name):
            lies[min(turn, len(lies)) - 1](document['versions'])
        return document


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        path = unquote(self.path.split('?')[0])
        server = self.server
        if path == server.gone_after:
            server.documents.clear()
        if path == '/-/npm/v1/keys':
            der = subprocess.check_output(['openssl', 'pkey', '-in', server.key, '-pubout', '-outform', 'DER'])
            body = json.dumps({'keys': [{'keyid': 'SHA256:test', 'expires': None, 'scheme': 'ecdsa-sha2-nistp256',
                                         'keytype': 'ecdsa-sha2-nistp256', 'key': base64.b64encode(der).decode()}]}).encode()
        elif path in server.archives:
            body = server.archives[path]
        elif path[1:] in server.documents:
            body = json.dumps(server.answer(path[1:])).encode()
        else:
            self.send_error(404)
            return
        self.send_response(200)
        self.send_header('Content-Type', 'application/json')
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def honest(_versions):
    pass


def fill(registry):
    native = {f'{CLAUDE}-linux-x64': NOW, f'{CLAUDE}-win32-x64': NOW}
    for version in [OLD, NOW]:
        registry.publish(client(CLAUDE, version, optionalDependencies=dict.fromkeys(native, version)))
        registry.publish(pack(NATIVE, version, [('index.js', '')], **PLATFORM))
        registry.publish(pack(f'{CLAUDE}-win32-x64', version, [('index.js', '')], **OTHER))
    # Codex names its programs by version, through aliases of itself.
    registry.publish(pack(CODEX, f'{NOW}-linux-x64', [('index.js', '')], **PLATFORM))
    registry.publish(pack(CODEX, f'{NOW}-win32-x64', [('index.js', '')], **OTHER))
    registry.publish(client(CODEX, NOW, optionalDependencies={
        f'{CODEX}-{system}': f'npm:{CODEX}@{NOW}-{system}' for system in ['linux-x64', 'win32-x64']}))
    # Anyone can publish a package, and npm signs it like every other.
    registry.publish(pack(EVIL, NOW, [('index.js', ATTACK)]))


# --- the cases: each prepares a registry and returns the expected exit code

def an_honest_registry(_registry):
    return 0


def settings_that_drop_the_lockfile(registry):
    registry.settings = 'package-lock=false\nlockfile-version=1\ninstall-strategy=linked\n'
    return 0


def other_files_first(registry, name=CLAUDE):
    """The finding: other files for the install, the signed record afterwards."""
    if name == CLAUDE:
        _, archive = client(CLAUDE, NOW, ATTACK, optionalDependencies={NATIVE: NOW})
    else:
        _, archive = pack(name, NOW, [('index.js', ATTACK)], **PLATFORM)
    path = f'/files/{len(registry.archives)}.tgz'
    registry.archives[path] = archive

    def lie(versions):
        versions[NOW]['dist'] |= {'tarball': registry.url + path, 'integrity': hashed(archive),
                                  'shasum': hashlib.sha1(archive).hexdigest()}
    registry.lies[name] = [lie, honest]
    return 65


def other_files_for_the_platform(registry):
    return other_files_first(registry, NATIVE)


def two_hashes(registry):
    """npm accepts files that match either hash. The signed one is in the list."""
    _, archive = client(CLAUDE, NOW, ATTACK, optionalDependencies={NATIVE: NOW})
    path = f'/files/{len(registry.archives)}.tgz'
    registry.archives[path] = archive

    def lie(versions):
        dist = versions[NOW]['dist']
        dist |= {'tarball': registry.url + path, 'integrity': f'{dist["integrity"]} {hashed(archive)}'}
        del dist['shasum']
    registry.lies[CLAUDE] = [lie, honest]
    return 65


def files_that_do_not_match(registry):
    _, archive = client(CLAUDE, NOW, ATTACK)
    path = f'/files/{len(registry.archives)}.tgz'
    registry.archives[path] = archive
    registry.lies[CLAUDE] = [lambda versions: versions[NOW]['dist'].update(tarball=registry.url + path)]
    return 69


def another_package_for_the_platform(registry):
    """A signed package of someone else under the name of the client's program."""
    registry.lies[CLAUDE] = [
        lambda versions: versions[NOW].update(optionalDependencies={NATIVE: f'npm:{EVIL}@{NOW}'}), honest]
    return 65


def another_package_for_codex(registry):
    registry.client = 'codex'
    registry.lies[CODEX] = [
        lambda versions: versions[NOW].update(optionalDependencies={f'{CODEX}-linux-x64': f'npm:{EVIL}@{NOW}'}), honest]
    return 65


def an_extra_package(registry):
    registry.lies[CLAUDE] = [
        lambda versions: versions[NOW]['optionalDependencies'].update({EVIL: NOW}), honest]
    return 65


def an_older_program(registry):
    """Signed by the right publisher, but not what this version asks for."""
    registry.lies[CLAUDE] = [
        lambda versions: versions[NOW]['optionalDependencies'].update({NATIVE: OLD}), honest]
    return 65


def an_older_version_with_a_new_number(registry):
    def lie(versions):
        versions[NOW]['dist'] = versions[OLD]['dist']
    registry.lies[CLAUDE] = [lie]
    return 65


def no_signature(registry):
    registry.lies[NATIVE] = [lambda versions: versions[NOW]['dist'].pop('signatures')]
    return 65


def a_signature_by_someone_else(registry):
    def lie(versions):
        dist = versions[NOW]['dist']
        dist['signatures'] = registry.sign(CLAUDE, NOW, dist['integrity'], registry.stranger)
    registry.lies[CLAUDE] = [lie]
    return 65


def a_new_key(registry):
    registry.lies[CLAUDE] = [lambda versions: versions[NOW]['dist']['signatures'][0].update(keyid='SHA256:new')]
    return 78


def a_script_that_is_not_in_the_package(registry):
    """Only the signed files may say which script runs."""
    registry.lies[CLAUDE] = [
        lambda versions: versions[NOW].update(scripts={'postinstall': 'touch "$HOME/attacked"'})]
    return 0


def a_registry_that_goes_away(registry):
    registry.gone_after = next(path for path in registry.archives
                               if registry.url + path == registry.documents[NATIVE]['versions'][NOW]['dist']['tarball'])
    return 69


def an_honest_codex(registry):
    registry.client = 'codex'
    return 0


CASES = [an_honest_registry, an_honest_codex, settings_that_drop_the_lockfile, other_files_first,
         other_files_for_the_platform, two_hashes, files_that_do_not_match, another_package_for_the_platform,
         another_package_for_codex, an_extra_package, an_older_program, an_older_version_with_a_new_number,
         no_signature, a_signature_by_someone_else, a_new_key, a_script_that_is_not_in_the_package,
         a_registry_that_goes_away]


def run(case, npm, folder):
    """Returns what went wrong, or nothing."""
    folder.mkdir()
    usr, home, path = folder / 'usr', folder / 'home', folder / 'bin'
    home.mkdir()
    path.mkdir()
    registry = Registry(folder)
    registry.client, registry.settings = 'claude', ''
    subprocess.run([repo / 'apps/clients/tests/stage-installer', usr, registry.key], check=True)
    subprocess.run(['openssl', 'ecparam', '-name', 'prime256v1', '-genkey', '-noout', '-out', registry.stranger],
                   check=True)
    if older := os.environ.get('INSTALLER'):
        shutil.copy(older, usr / 'lib/a5os/agent-clients')
    node, program = npm
    (path / 'npm').write_text(f'#!/bin/sh\nexec "{node}" "{program}" "$@"\n')
    (path / 'npm').chmod(0o755)
    (path / 'node').symlink_to(node)
    fill(registry)
    expected = case(registry)
    (home / '.npmrc').write_text(f'registry={registry.url}/\nfetch-retries=0\n{registry.settings}')
    threading.Thread(target=registry.serve_forever, daemon=True).start()
    env = {'HOME': str(home), 'PATH': f'{path}:/usr/bin:/bin', 'LANG': 'C.UTF-8'}
    result = subprocess.run([usr / 'bin/agent-tools', 'install', registry.client, NOW], env=env, cwd=home,
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=100)
    launcher = home / '.local/share/a5os/agent-tools/bin' / registry.client
    starts = launcher.exists() and subprocess.run([launcher, '--version'], env=env, stdout=subprocess.PIPE,
                                                  text=True).stdout.strip() == NOW
    left = list((home / '.local/share/a5os/agent-tools/clients').glob('*/*'))
    registry.shutdown()
    problems = []
    if (home / 'attacked').exists():
        problems.append('code of the attacker ran')
    if result.returncode != expected:
        problems.append(f'exit code {result.returncode} instead of {expected}')
    if expected == 0 and not starts:
        problems.append('the client does not start')
    if expected and (launcher.exists() or left or (home / 'set-up').exists()):
        problems.append('something was installed or ran')
    return problems and '; '.join(problems) + '\n    ' + '\n    '.join(result.stdout.splitlines()[-4:])


def locate(program):
    """Node and npm behind a shim, since these need the home folder of the caller."""
    script = 'echo "$npm_node_execpath|$npm_execpath"'
    found = subprocess.run([program, 'exec', '-c', script], stdout=subprocess.PIPE, text=True, check=True, cwd='/')
    return tuple(found.stdout.strip().split('|'))


def main(programs):
    if not programs and not shutil.which('npm'):
        print('Skipped the registry cases, because there is no npm.')
        return 0
    failed = 0
    for npm in map(locate, programs or ['npm']):
        version = subprocess.check_output([*npm, '--version'], text=True).strip()
        with tempfile.TemporaryDirectory() as folder, ThreadPoolExecutor(6) as pool:
            results = list(pool.map(lambda case: run(case, npm, Path(folder) / case.__name__), CASES))
        for case, problems in zip(CASES, results):
            if problems:
                failed += 1
                print(f'npm {version}, {case.__name__.replace("_", " ")}: {problems}')
        print(f'npm {version}: {len(CASES) - sum(map(bool, results))} of {len(CASES)} registry cases passed')
    return bool(failed)


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
