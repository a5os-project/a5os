"""Permissions, refusals, limits, cancellation and callers."""
import json
import time

from gi.repository import GLib

from fakes import HOME, ROOT, Broker, Client, Desktop, until

SEARCH = ('files.search', {'query': 'invoice'})
GRANTS = ROOT / 'state/a5os/actions/grants.json'
desktop = Desktop()


def expect_prompt(kind, title, client='test', workspace=''):
    (_id, *shown, details), reply = desktop.wait_for_prompt()
    assert shown == [kind, client, workspace, title], shown
    return dict(details), reply


def reset():
    desktop.answer = 'allowed'
    Client().method('RevokeAll', '(s)', '').result()
    desktop.take()
    desktop.no_prompt()
    while not desktop.withdrawn.empty():
        desktop.withdrawn.get()


def check_requests():
    client = Client()
    for action, arguments, error in [
        ('power.off', {}, 'UnknownAction'),
        ('files.search', '{', 'InvalidArguments'),
        ('files.search', {'query': 'a' * 20000}, 'InvalidArguments'),
        ('files.search', {'query': 'ab', 'x' * 9000: 1}, 'InvalidArguments'),
        ('windows.attention', {'id': '42'}, 'InvalidArguments'),
        # No agent moves the keyboard to another window.
        ('windows.focus', {'id': 'k3f9-7'}, 'Denied'),
        ('settings.open', {'panel': 'nonsense'}, 'InvalidArguments'),
        # A program outside a sandbox changes nothing, and nobody is asked.
        ('settings.set', {'key': 'bluetooth.enabled', 'value': False}, 'Denied'),
        ('files.open', {'uri': f'file://{HOME}/a.pdf'}, 'Denied'),
    ]:
        assert client.fails(action, arguments) == error, action
    for name in ['test', 'label:', 'label:a\nb', 'root:a', 'label:' + 'x' * 41]:
        assert client.fails(*SEARCH, client=name) == 'InvalidArguments'
    for request in ['a b', '../x', 'x' * 65]:
        assert client.fails(*SEARCH, request=request) == 'InvalidArguments'
    desktop.no_prompt()
    assert desktop.take() == []


def check_grant():
    client = Client()
    outside = 'file:///etc/invoice'
    desktop.files = [
        (f'file://{HOME}/Documents/Invoice%201.pdf', 'Invoice 1.pdf', 'file', 'application/pdf', 5),
        (f'file://{HOME}/.private/invoice', 'invoice', 'file', 'text/plain', 5),
        (outside, 'invoice', 'file', 'text/plain', 5)]
    desktop.answer = 'denied'
    assert client.fails(*SEARCH) == 'Denied'
    details, _ = expect_prompt('grant', 'Search file names in your home folder?')
    assert details == {'First request': 'Search file names for “invoice”'}
    assert desktop.take() == [] and client.grants() == []
    desktop.answer = 'allowed'
    watcher = Client()
    watcher.watch('GrantsChanged')
    result = client.call(*SEARCH)
    assert result == {'complete': True, 'matches': [{
        'uri': f'file://{HOME}/Documents/Invoice%201.pdf', 'name': 'Invoice 1.pdf',
        'folder': '~/Documents', 'kind': 'file', 'type': 'application/pdf'}]}, result
    desktop.wait_for_prompt()
    watcher.signals(1)
    client.call('files.search', {'query': 'other', 'limit': 3})
    desktop.no_prompt()
    assert desktop.take() == [('Find', 'invoice', 10), ('Find', 'other', 3)]
    (_, name, scope, created), = client.grants()
    assert (name, scope) == ('label:test', 'files.names') and abs(created - time.time()) < 60
    assert GRANTS.stat().st_mode & 0o777 == 0o600 and GRANTS.parent.stat().st_mode & 0o777 == 0o700
    # Another name and another kind of access each ask again.
    desktop.answer = 'denied'
    assert client.fails(*SEARCH, client='label:other') == 'Denied'
    expect_prompt('grant', 'Search file names in your home folder?', 'other')
    assert client.fails('windows.list', {}) == 'Denied'
    expect_prompt('grant', 'See open windows and their titles?')
    # Locked, or the extension is off.
    desktop.take()
    desktop.ready = False
    assert client.fails(*SEARCH) == 'Unavailable'
    desktop.release('org.gnome.Shell')
    assert client.fails(*SEARCH) == 'Unavailable'
    desktop.own('org.gnome.Shell')
    desktop.ready = True
    assert desktop.take() == []
    desktop.release('io.github.andershfranzen.Harbor')
    assert client.fails(*SEARCH) == 'Unavailable'
    desktop.own('io.github.andershfranzen.Harbor')


def check_answers():
    client = Client()
    for answer, error in [('expired', 'NoApproval'), ('locked', 'Unavailable'), ('closed', 'Unavailable'),
                          ('busy', 'Busy'), ('ALLOWED', 'NoApproval'), ('', 'NoApproval')]:
        desktop.answer = answer or None
        call = client.start(*SEARCH)
        _, reply = desktop.wait_for_prompt()
        if not answer:
            reply.return_dbus_error('org.freedesktop.DBus.Error.Failed', 'Gone')
        assert call.error() == error, answer
    assert desktop.take() == [] and client.grants() == []


def check_cancel():
    client, other = Client(), Client()
    desktop.answer = None
    call = client.start(*SEARCH)
    (shown, *_), reply = desktop.wait_for_prompt()
    other.cancel(call)              # Someone else's request
    time.sleep(.1)
    assert call.done.empty() and desktop.withdrawn.empty()
    assert client.fails(*SEARCH, request=call.request) == 'InvalidArguments'
    client.cancel(call)
    assert call.error() == 'Cancelled'
    assert desktop.withdrawn.get(timeout=3) == shown
    reply.return_value(GLib.Variant('(s)', ('allowed',)))   # Too late
    # A caller that leaves
    leaver = Client()
    leaver.start(*SEARCH)
    (shown, *_), reply = desktop.wait_for_prompt()
    leaver.close()
    assert desktop.withdrawn.get(timeout=3) == shown
    reply.return_value(GLib.Variant('(s)', ('allowed',)))
    # Revoking also withdraws a question that is still open.
    call = client.start(*SEARCH)
    (shown, *_), reply = desktop.wait_for_prompt()
    other.method('RevokeAll', '(s)', 'label:test').result()
    assert call.error() == 'Cancelled' and desktop.withdrawn.get(timeout=3) == shown
    reply.return_value(GLib.Variant('(s)', ('allowed',)))
    time.sleep(.2)
    assert desktop.take() == [] and other.grants() == []


def check_parallel():
    client = Client()
    desktop.answer = None
    calls = [client.start(*SEARCH) for _ in range(4)]
    _, reply = desktop.wait_for_prompt()
    assert client.fails(*SEARCH) == 'Busy'
    assert Client().fails(*SEARCH) == 'Busy', 'The same name on another connection'
    time.sleep(.1)
    desktop.no_prompt()
    reply.return_value(GLib.Variant('(s)', ('allowed',)))
    for call in calls:
        call.result()
    desktop.no_prompt()
    assert len(client.grants()) == 1
    # Sixteen in total
    crowd = [Client(f'label:c{index}') for index in range(5)]
    calls = [(c, c.start(*SEARCH)) for c in crowd[:4] for _ in range(4)]
    for _ in range(4):
        desktop.wait_for_prompt()
    assert crowd[4].fails(*SEARCH) == 'Busy'
    # Newest first, since a waiting call would otherwise ask its own question.
    for owner, call in reversed(calls):
        owner.cancel(call)
        assert call.error() == 'Cancelled'
    desktop.answer = 'allowed'
    crowd[4].call(*SEARCH)
    desktop.wait_for_prompt()


def check_running():
    client = Client()
    client.call(*SEARCH)
    desktop.wait_for_prompt()
    desktop.hold.add('Find')
    call = client.start(*SEARCH)
    until(lambda: len(desktop.calls) == 2)
    (grant, *_), = client.grants()
    assert client.method('Revoke', '(s)', 'nonsense').error() == 'NotFound'
    client.method('Revoke', '(s)', grant).result()
    assert call.error() == 'Cancelled' and client.grants() == []
    call = client.start(*SEARCH)
    desktop.wait_for_prompt()
    began = time.monotonic()
    assert call.error() == 'TimedOut' and 2.5 < time.monotonic() - began < 4
    desktop.hold.clear()


def check_windows():
    client = Client()
    desktop.windows = [('k3f9-7', 'org.a5os.Editor.desktop', 'Editor', 'x' * 300, 2, False, True)]
    listed = client.call('windows.list', {})
    assert listed == {'truncated': True, 'windows': [{
        'id': 'k3f9-7', 'app': 'org.a5os.Editor.desktop', 'app_name': 'Editor', 'title': 'x' * 200,
        'workspace': 2, 'focused': False, 'minimized': True}]}, listed
    desktop.wait_for_prompt()
    desktop.take()
    # The permission to see windows, also one from an older version, is only that.
    assert [row[2] for row in client.grants()] == ['windows']
    for agent in [client, Client('workspace:ui')]:
        assert agent.fails('windows.focus', {'id': 'k3f9-7'}) == 'Denied'
    desktop.no_prompt()
    assert desktop.take() == []
    assert client.call('windows.attention', {'id': 'k3f9-7'}) == {}
    details, _ = expect_prompt('grant', 'Mark windows as needing your attention?')
    assert details == {'First request': 'Mark a window as needing attention'}
    assert desktop.take() == [('MarkWindow', 'k3f9-7')]
    desktop.found = False
    assert client.fails('windows.attention', {'id': 'k3f9-9'}) == 'NotFound'
    desktop.found = True
    desktop.take()
    # The last argument lets a window take the keyboard. An agent never gets
    # that, not even right after the person clicked Allow.
    for _ in range(2):
        client.call('settings.open', {'panel': 'bluetooth'})
        assert desktop.take() == [('OpenSettings', 'bluetooth', False)]
    expect_prompt('grant', 'Open pages in Settings?')


def check_workspace():
    agent = Client('workspace:ui')
    agent.call(*SEARCH)
    expect_prompt('grant', 'Search file names in your home folder?', '', 'ui')
    agent.call(*SEARCH)
    desktop.no_prompt()
    # A plain label with the same name is someone else.
    desktop.answer = 'denied'
    assert agent.fails(*SEARCH, client='label:ui') == 'Denied'
    desktop.wait_for_prompt()
    assert len(agent.grants()) == 1 and not GRANTS.read_text().count('workspace')
    # The name was reused by another run.
    desktop.invocation = bytes(range(1, 17))
    assert agent.fails(*SEARCH) == 'Denied'
    desktop.wait_for_prompt()
    assert agent.grants() == [], 'A stopped workspace kept its permission'
    for unit, words in [('a5os-agent-other.service', None), ('app-ghostty.scope', None), ('', None),
                        (None, ['/usr/bin/a5os-agent', 'server', 'ui', 'desktop']),
                        (None, ['/usr/bin/a5os-agent', 'server', 'other', 'desktop', '--sandbox'])]:
        saved = desktop.unit, desktop.words
        desktop.unit = saved[0] if unit is None else unit
        desktop.words = words or saved[1]
        assert agent.fails(*SEARCH) == 'Denied', (unit, words)
        desktop.no_prompt()
        desktop.unit, desktop.words = saved


def check_blocked():
    """Block This Workspace in the dialog ends everything, and does not say so."""
    agent, other = Client('workspace:ui'), Client()
    watcher = Client()
    for client in [agent, other]:
        for action, arguments in [('windows.list', {}), SEARCH]:
            client.call(action, arguments)
            desktop.wait_for_prompt()
    desktop.answer = 'denied'
    refused = agent.start('files.reveal', {'uri': f'file://{HOME}'}).done.get(timeout=5)
    desktop.wait_for_prompt()
    assert refused[0] == 'Denied' and len(agent.grants()) == 4
    # One call runs, one asks and one waits for its turn to ask.
    desktop.take()
    desktop.hold.add('Find')
    running, theirs = agent.start(*SEARCH), other.start(*SEARCH)
    until(lambda: len(desktop.calls) == 2)
    desktop.answer = None
    asking = agent.start('settings.open', {'panel': 'dock'})
    _, reply = desktop.wait_for_prompt()
    waiting = agent.start('apps.launch', {'app': 'org.a5os.Editor.desktop'})
    time.sleep(.2)
    watcher.watch('GrantsChanged')
    reply.return_value(GLib.Variant('(s)', ('blocked',)))
    for call in [asking, waiting, running]:
        assert call.done.get(timeout=5) == refused, 'It can tell this from a refusal'
    watcher.signals(1)
    # Nobody else is affected.
    assert [row[1:3] for row in agent.grants()] == [('label:test', 'windows'), ('label:test', 'files.names')]
    for held in desktop.held:
        held.return_value(GLib.Variant('(a(ssssx)b)', ([], True)))
    theirs.result()
    desktop.hold.clear()
    desktop.held.clear()
    assert [call[0] for call in desktop.take()] == ['Find', 'Find']
    # The dialog answers for the person from now on.
    desktop.answer = 'denied'
    for action, arguments in [('windows.list', {}), SEARCH]:
        assert agent.start(action, arguments).done.get(timeout=5) == refused, action
        desktop.wait_for_prompt()
    assert desktop.take() == []
    # Unblocked, it starts with nothing and asks again.
    desktop.answer = 'allowed'
    agent.call('windows.list', {})
    desktop.wait_for_prompt()


def check_plans():
    launcher, other = Client(), Client()
    launcher.watch('Progress')
    other.watch('Progress')
    steps = [('settings.open', {'panel': 'dock'}), ('windows.focus', {'id': '7'}),
             ('files.search', {'query': 'invoice'})]
    described = launcher.describe(*steps)
    assert described[0] == {'title': 'Open Dock in Settings', 'detail': '', 'tier': 'navigate'}, described
    # Only the focused launcher may skip the question.
    assert launcher.plan(*steps).error() == 'NoApproval'
    desktop.focused = launcher.bus.get_unique_name()
    assert other.plan(*steps).error() == 'NoApproval'
    for bad in [[], steps * 2, [*steps, ('power.off', {})], [('windows.focus', {'id': 'k3f9-7'})],
                [*steps, ('windows.attention', {'id': '7'})]]:
        assert launcher.plan(*bad).error() in ('InvalidArguments', 'UnknownAction', 'Denied'), bad
    assert desktop.take() == []
    results = json.loads(launcher.plan(*steps).result())
    assert [step['state'] for step in results] == ['done'] * 3, results
    assert desktop.take() == [('OpenSettings', 'dock', True), ('ActivateWindow', '7'), ('Find', 'invoice', 10)]
    assert launcher.signals(6) == [('plan', step, state) for step in range(3) for state in ('running', 'done')]
    # Stop at the first failure, without undoing what came before.
    desktop.found = False
    results = json.loads(launcher.plan(steps[2], *steps[:2]).result())
    assert [step['state'] for step in results] == ['done', 'failed', 'skipped'], results
    assert results[1]['error'] == 'not-found' and results[1]['message']
    assert [state for *_, state in launcher.signals(5)] == ['running', 'done', 'running', 'failed', 'skipped']
    desktop.found = True
    desktop.take()
    # Cancelling lets the current step finish and skips the rest.
    desktop.hold.add('Find')
    call = launcher.plan(steps[2], *steps[:2])
    until(lambda: desktop.calls)
    assert launcher.plan(steps[0], request='second').error() == 'Busy'
    desktop.focused = None              # The first step took the focus
    launcher.cancel(call)
    desktop.held.pop().return_value(GLib.Variant('(a(ssssx)b)', ([], True)))
    desktop.hold.clear()
    assert [step['state'] for step in json.loads(call.result())] == ['done', 'skipped', 'skipped']
    assert desktop.take() == [('Find', 'invoice', 10)]
    assert launcher.signals(4)[-1] == ('plan', 2, 'skipped')
    desktop.no_prompt()
    assert launcher.grants() == [] and other.seen == []
    desktop.release('org.gnome.Shell')
    assert launcher.plan(steps[0]).error() == 'Unavailable'
    desktop.own('org.gnome.Shell')


def check_storage():
    client = Client()
    client.call(*SEARCH)
    desktop.wait_for_prompt()
    good = GRANTS.read_text()
    for text in ['{"version": 1, "grants": [', good.replace('"version":1', '"version":2')]:
        GRANTS.write_text(text)
        assert client.grants() == []
        client.call(*SEARCH)        # Approved once, but not remembered
        desktop.wait_for_prompt()
        client.method('RevokeAll', '(s)', '').result()
        assert GRANTS.read_text() == text
    GRANTS.write_text(good)
    client.call(*SEARCH)
    desktop.no_prompt()


with Broker() as broker:
    for check in [check_requests, check_grant, check_answers, check_cancel, check_parallel, check_running,
                  check_windows, check_workspace, check_blocked, check_plans, check_storage]:
        check()
        if check is not check_storage:
            reset()
        print('Broker PASS', check.__name__.removeprefix('check_').replace('_', ' '))
# Permissions outlive the broker.
with Broker():
    client = Client()
    client.call(*SEARCH)
    desktop.no_prompt()
