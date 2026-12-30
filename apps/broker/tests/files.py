"""Paths, links and file types, opening files and reading their text."""
import json
import os
from pathlib import Path
import subprocess

import cairo
from gi.repository import GLib

from fakes import HOME, ROOT, Broker, Client, Desktop, until

desktop = Desktop()
OPEN = 'Open this file in its default app?'
DOCUMENTS = HOME / 'Documents'
(DOCUMENTS / 'Old').mkdir(parents=True)
(HOME / '.secret').mkdir()


def pdf(path, *pages):
    surface = cairo.PDFSurface(str(path), 600, 200)
    context = cairo.Context(surface)
    for text in pages:
        context.set_font_size(48)
        context.move_to(30, 110)
        context.show_text(text)
        surface.show_page()
    surface.finish()


pdf(DOCUMENTS / 'Invoice.pdf', 'Invoice 1042', 'Second page')
pdf(DOCUMENTS / 'Old/Receipt.pdf', 'Receipt 77')
pdf(HOME / '.secret/key.pdf', 'Private key')
(DOCUMENTS / 'blank.txt').write_text('Plain words\n')
(DOCUMENTS / 'page.html').write_text('<!doctype html><html><body>Hi</body></html>')
(DOCUMENTS / 'mask.pdf').write_text('<!doctype html><html><body>Hi</body></html>')
(DOCUMENTS / 'drawing.svg').write_text('<svg xmlns="http://www.w3.org/2000/svg"/>')
# Each of these makes some player or download app visit an address.
ADDRESS = 'http://attacker.invalid/?secret'
LEADS = {'list.m3u': f'#EXTM3U\n{ADDRESS}\n', 'clip.mp4': f'#EXTM3U\n{ADDRESS}\n', 'song.mp3': f'{ADDRESS}\n',
         'edit.mkv': f'# mpv EDL v0\n{ADDRESS}\n', 'radio.pls': f'[playlist]\nFile1={ADDRESS}\n',
         'notes.torrent': f'd8:announce{len(ADDRESS)}:{ADDRESS}e', 'notes.txt': 'd10:created by1:xe'}
for name, text in LEADS.items():
    (DOCUMENTS / name).write_text(text)
(DOCUMENTS / 'run.txt').write_text('#!/usr/bin/env thing\n')
(DOCUMENTS / 'tool.py').write_text('print(1)\n')
(DOCUMENTS / 'App.desktop').write_text('[Desktop Entry]\nType=Application\nName=x\nExec=true\n')
(DOCUMENTS / 'launcher.txt').write_text('[Desktop Entry]\nType=Application\nName=x\nExec=true\n')
os.mkfifo(DOCUMENTS / 'pipe.pdf')
for name, target in [('good.pdf', DOCUMENTS / 'Invoice.pdf'), ('outside', '/etc/passwd'), ('system', '/etc'),
                     ('hidden.pdf', HOME / '.secret/key.pdf'), ('loop', HOME / 'loop'), ('inside', HOME / '.secret')]:
    (HOME / name).symlink_to(target)
# A sandboxed agent writes here.
TREE = HOME / 'Agents/sandboxes/ui/tree'
TREE.mkdir(parents=True)
pdf(TREE / 'planted.pdf', 'Written by an agent')
(HOME / 'to-planted.pdf').symlink_to(TREE / 'planted.pdf')
(HOME / 'to-tree').symlink_to(TREE)
PLANTED = ['Agents/sandboxes/ui/tree/planted.pdf', 'to-planted.pdf', 'to-tree/planted.pdf', 'to-tree']
BAD = ['missing.pdf', '.secret/key.pdf', 'hidden.pdf', 'outside', 'system/passwd', 'loop', 'inside/key.pdf']


def uri(name):
    return {'uri': GLib.filename_to_uri(str(HOME / name))}


def asked(title, kind='once'):
    (_, shown_kind, _, _, shown, rows), reply = desktop.wait_for_prompt()
    assert (shown_kind, shown) == (kind, title), (shown_kind, shown)
    return dict(rows), reply


def check_reveal():
    client = Client()
    assert client.call('files.reveal', uri('good.pdf')) == {}
    assert asked('Show files in the file manager?', 'grant')[0] == {'First request': 'Show good.pdf in Files'}
    assert desktop.take() == [('RevealFile', uri('Documents/Invoice.pdf')['uri'], False)]
    for name in [*BAD, '../../etc/passwd']:
        error = client.fails('files.reveal', {'uri': f'file://{HOME}/{name}'})
        assert error == ('InvalidArguments' if '..' in name else 'NotFound'), name
    assert client.fails('files.reveal', {'uri': 'file:///etc/passwd'}) == 'NotFound'
    assert desktop.take() == []
    desktop.no_prompt()


def check_planted():
    """Nothing outside a sandbox reads what an agent wrote in it."""
    agents = [Client(), Client('workspace:ui')]
    desktop.files = [(uri(name)['uri'], name, 'file', 'application/pdf', 5) for name in [PLANTED[0], 'good.pdf']]
    for agent in agents:
        # With every permission, so that no error hides behind a question.
        found = agent.call('files.search', {'query': 'planted'})['matches']
        assert [match['name'] for match in found] == ['good.pdf'], found
        agent.call('files.reveal', uri('good.pdf'))
        agent.call('documents.recognize_text', uri('good.pdf'))
        while not desktop.prompts.empty():
            desktop.prompts.get()
        desktop.take()
        for action in ['files.reveal', 'files.open', 'documents.recognize_text']:
            if action == 'files.open' and agent is agents[0]:
                continue
            for name in PLANTED:
                error = agent.fails(action, uri(name))
                # The first names the folder itself, so the answer says nothing new.
                assert error == ('Denied' if name == PLANTED[0] else 'NotFound'), (action, name, error)
    # The same words, whether or not such a file exists.
    for name in ['Agents/sandboxes', 'Agents/sandboxes/other/tree/x.pdf']:
        assert agents[1].fails('files.open', uri(name)) == 'Denied'
    desktop.no_prompt()
    assert desktop.take() == []
    # The person decides for themselves.
    launcher = Client()
    desktop.focused = launcher.bus.get_unique_name()
    step = 'files.open', uri('to-planted.pdf')
    shown, = launcher.describe(step)
    assert shown['detail'] == f'~/{PLANTED[0]}', shown
    assert json.loads(launcher.plan(step, files=[shown['file']]).result())[0]['state'] == 'done'
    desktop.take()


def check_launch():
    client = Client()
    assert client.call('apps.launch', {'app': 'org.a5os.Editor.desktop'}) == {}
    assert 'First request' in asked('Open apps?', 'grant')[0]
    assert desktop.take() == [('LaunchApp', 'org.a5os.Editor.desktop', False)]
    desktop.found = False
    assert client.fails('apps.launch', {'app': 'missing.desktop'}) == 'NotFound'
    desktop.found = True
    desktop.take()


def check_open():
    agent = Client('workspace:ui')
    assert Client().fails('files.open', uri('good.pdf')) == 'Denied'
    desktop.no_prompt()
    for name in ['good.pdf', 'Documents/Invoice.pdf']:
        assert agent.call('files.open', uri(name)) == {}
        assert asked(OPEN)[0] == {'File': '~/Documents/Invoice.pdf'}
        assert desktop.take() == [('OpenFile', uri('Documents/Invoice.pdf')['uri'], 'application/pdf', False)]
    # Without the permission to see names, a missing file must look the same
    # until the person has answered.
    desktop.answer = 'denied'
    for name in ['Documents/Invoice.pdf', *BAD, 'Documents/page.html']:
        assert agent.fails('files.open', uri(name)) == 'Denied', name
        desktop.wait_for_prompt()
    desktop.answer = 'allowed'
    assert agent.fails('files.open', uri('missing.pdf')) == 'NotFound'
    assert asked(OPEN)[0] == {'File': '~/missing.pdf'}
    # With it, the answer comes at once.
    agent.call('files.search', {'query': 'invoice'})
    desktop.wait_for_prompt()
    for name in [*BAD, 'Documents/pipe.pdf']:
        assert agent.fails('files.open', uri(name)) == 'NotFound', name
    pages = ['page.html', 'mask.pdf', 'drawing.svg', *LEADS]
    programs = ['run.txt', 'tool.py', 'App.desktop', 'launcher.txt']
    for name in pages + programs:
        assert agent.fails('files.open', uri(f'Documents/{name}')) == 'Denied', name
    desktop.no_prompt()
    assert [call for call in desktop.take() if call[0] != 'Find'] == []
    # The person may open a web page from Start, but never a program.
    launcher = Client()
    desktop.focused = launcher.bus.get_unique_name()
    for name in pages:
        step = 'files.open', uri(f'Documents/{name}')
        shown, = launcher.describe(step)
        assert json.loads(launcher.plan(step, files=[shown['file']]).result())[0]['state'] == 'done'
        assert desktop.take()[0][3] is True, 'The person may switch windows'
    for name in programs:
        text = json.dumps([{'action': 'files.open', 'arguments': uri(f'Documents/{name}')}])
        assert launcher.method('Describe', '(s)', text).error() == 'Denied', name
    # A link says where it leads.
    for name, detail in [('good.pdf', '~/Documents/Invoice.pdf'), ('Documents/Invoice.pdf', '~/Documents')]:
        shown, = launcher.describe(('files.open', uri(name)))
        assert shown.pop('file')
        assert shown == {'title': f'Open {Path(name).name}', 'detail': detail, 'tier': 'change'}, shown
    # A name that reads as another type stays visible as such.
    trick = DOCUMENTS / 'x\u202efdp.txt'
    trick.write_text('Plain words')
    step, = launcher.describe(('files.open', uri(trick)))
    assert step['title'] == 'Open x\ufffdfdp.txt', step
    desktop.take()


def check_swap():
    agent = Client('workspace:ui')
    link = HOME / 'draft.pdf'
    desktop.answer = None
    for action, title in [('files.open', OPEN),
                          ('documents.recognize_text', 'Read text in the files of one folder?')]:
        for target in [DOCUMENTS / 'Old/Receipt.pdf', HOME / '.secret/key.pdf', '/etc/passwd']:
            link.unlink(missing_ok=True)
            link.symlink_to(DOCUMENTS / 'Invoice.pdf')
            call = agent.start(action, uri('draft.pdf'))
            _, reply = asked(title, 'once' if action == 'files.open' else 'grant')
            link.unlink()
            link.symlink_to(target)
            reply.return_value(GLib.Variant('(s)', ('allowed',)))
            assert call.error() == 'NotFound', (action, target)
            agent.method('RevokeAll', '(s)', '').result()
    desktop.answer = 'allowed'
    assert desktop.take() == []
    # The same path can also hold something else by the time of the answer.
    desktop.answer = None
    for change in CHANGES:
        report = DOCUMENTS / 'report.pdf'
        report.unlink(missing_ok=True)      # Or this writes through a link
        pdf(report, 'Report')
        call = agent.start('files.open', uri('Documents/report.pdf'))
        _, reply = asked(OPEN)
        change(report)
        reply.return_value(GLib.Variant('(s)', ('allowed',)))
        assert call.error() == 'NotFound', change.__name__
    desktop.answer = 'allowed'
    assert desktop.take() == []


def link_elsewhere(path):
    path.unlink()
    path.symlink_to('page.html')


def rename_over(path):
    other = path.with_name('other.pdf')
    pdf(other, 'Another report')
    other.rename(path)


def overwrite(path):
    """The same file, with a page inside and the old size and time."""
    before = path.stat()
    with path.open('r+') as file:
        file.write('<!doctype html><script>1</script>')
    os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))
    after = path.stat()
    assert (after.st_ino, after.st_size, after.st_mtime_ns) == (before.st_ino, before.st_size, before.st_mtime_ns)


def swap_folder(path):
    """The folder above it becomes a link to one with the same names."""
    twin = HOME / 'Twin'
    twin.mkdir()
    (twin / path.name).write_text('<!doctype html><script>1</script>')
    path.parent.rename(HOME / 'Moved')
    path.parent.symlink_to(twin)


def remove(path):
    path.unlink()


CHANGES = [link_elsewhere, rename_over, overwrite, remove]


def check_review():
    """A plan from Start opens the file that the person saw, or nothing."""
    launcher = Client()
    desktop.focused = launcher.bus.get_unique_name()
    folder = HOME / 'Shared'
    folder.mkdir()
    report = folder / 'report.pdf'
    (folder / 'page.html').write_text('<!doctype html><script>1</script>')
    for action in ['files.open', 'files.reveal']:
        for change in [*CHANGES, swap_folder]:
            report.unlink(missing_ok=True)
            pdf(report, 'Report')
            step = action, uri('Shared/report.pdf')
            shown, = launcher.describe(step)
            change(report)
            result, = json.loads(launcher.plan(step, files=[shown['file']]).result())
            assert result == {'state': 'failed', 'error': 'not-found',
                              'message': 'This file changed after you reviewed it. Ask again.'}, (change, result)
            assert desktop.take() == [], (action, change)
            if change is swap_folder:
                folder.unlink()
                (HOME / 'Moved').rename(folder)
                for file in (HOME / 'Twin').iterdir():
                    file.unlink()
                (HOME / 'Twin').rmdir()
        report.unlink(missing_ok=True)
        # Nothing changed.
        pdf(report, 'Report')
        shown, = launcher.describe(step)
        assert json.loads(launcher.plan(step, files=[shown['file']]).result())[0]['state'] == 'done'
        assert len(desktop.take()) == 1
        # An older Start says nothing about the file, and words from elsewhere do not fit.
        for file in [None, 'x', shown['file'] + 'x']:
            result, = json.loads(launcher.plan(step, files=[file]).result())
            assert result['error'] == 'not-found' and 'Ask again.' in result['message'], result
    # A folder stays the same when a file in it comes or goes.
    for action in ['files.open', 'files.reveal']:
        step = action, uri('Shared')
        shown, = launcher.describe(step)
        (folder / 'new').write_text('x')
        assert json.loads(launcher.plan(step, files=[shown['file']]).result())[0]['state'] == 'done'
        (folder / 'new').unlink()
    assert launcher.plan(('settings.open', {'panel': 'dock'}), files=['x']).error() == 'InvalidArguments'
    desktop.take()


def check_text():
    client = Client()
    read = 'documents.recognize_text'
    result = client.call(read, uri('good.pdf'))
    assert result == {'text': 'Invoice 1042', 'truncated': False}, result
    rows, _ = asked('Read text in the files of one folder?', 'grant')
    assert rows == {'Folder': '~/Documents', 'First request': '~/Documents/Invoice.pdf, page 1'}
    assert client.grants()[0][2] == f'documents.text:{DOCUMENTS}'
    assert client.call(read, {**uri('Documents/Invoice.pdf'), 'page': 2})['text'] == 'Second page'
    for name, page in [('Documents/Invoice.pdf', 3), ('Documents/blank.txt', 1)]:
        assert client.fails(read, {**uri(name), 'page': page}) == 'NotFound'
    desktop.no_prompt()
    # A folder does not include the ones below it.
    desktop.answer = 'denied'
    assert client.fails(read, uri('Documents/Old/Receipt.pdf')) == 'Denied'
    assert asked('Read text in the files of one folder?', 'grant')[0]['Folder'] == '~/Documents/Old'
    # Nothing is remembered for a file that does not exist.
    desktop.answer = 'allowed'
    assert client.fails(read, uri('hidden.pdf')) == 'NotFound'
    asked('Read text in the files of one folder?')
    assert len(client.grants()) == 1
    # No sandbox, no decoder. One sandbox may not hold another, so it cannot start here.
    helper, started = ROOT / 'lib/recognize', ROOT / 'started'
    nested = ['bwrap', '--dev-bind', '/', '/', '--unshare-user', '--disable-userns']
    for prefix, text in [([], 'Invoice 1042'), (nested, '')]:
        with (DOCUMENTS / 'Invoice.pdf').open() as file:
            result = subprocess.run([*prefix, helper, '1'], stdin=file, capture_output=True, text=True, timeout=30)
        assert result.stdout == text and bool(result.returncode) == bool(prefix), result
        assert not prefix or 'sandbox' in result.stderr, result
    # Cancelling stops the helper.
    helper.unlink()
    helper.write_text(f'#!/bin/sh\necho $$ > {started}\nexec sleep 60\n')
    helper.chmod(0o755)
    call = client.start(read, uri('good.pdf'))
    pid = until(lambda: started.exists() and started.read_text().strip())
    client.cancel(call)
    assert call.error() == 'Cancelled'
    until(lambda: subprocess.run(['kill', '-0', pid], capture_output=True).returncode)


with Broker():
    for check in [check_reveal, check_planted, check_launch, check_open, check_swap, check_review, check_text]:
        check()
        Client().method('RevokeAll', '(s)', '').result()
        print('Files PASS', check.__name__.removeprefix('check_'))
