"""An agent changes a file that the person has reviewed, through memory that it mapped before.

Such a write leaves the time of the last change as it was, for good on tmpfs and for a moment
on a disk. session.sh runs this on both.
"""
import json
import mmap
import os
import stat
import threading
import time

from gi.repository import GLib

from fakes import HOME, ROOT, Broker, Client, Desktop

PDF, PAGE = b'%PDF-1.7\n', b'<!doctype html><script>1</script>'
SIZE = 3 << 20      # More than one read
COPY = 'Opens a read-only copy, because a workspace can change the original.'
CHANGED = 'This file changed after you reviewed it. Ask again.'
desktop, launcher = Desktop(), Client()
desktop.focused = launcher.bus.get_unique_name()
opened = ROOT / 'cache/a5os/opened'
workspace = HOME / 'Agents/sandboxes/ui'
shared, documents = HOME / 'Shared', HOME / 'Documents'
for folder in (workspace / 'tree', shared, documents):
    folder.mkdir(parents=True)


def policy(*write, **other):
    (workspace / 'policy.json').write_text(json.dumps({'version': 1, 'write': [str(p) for p in write], **other}))


class Report:
    """A file without a suffix, so its content decides which app opens it. The agent keeps
    its memory, and no longer has the file itself open."""
    def __init__(self, path):
        self.path = path
        path.write_bytes(PDF.ljust(SIZE, b' '))
        with path.open('r+b') as file:
            self.memory = mmap.mmap(file.fileno(), SIZE)
        # Only the first write to a page sets the time of the change. Later ones do not,
        # until a disk has stored the page.
        self.become(PDF)

    def become(self, start):
        self.memory[:64] = start.ljust(64, b' ')

    def close(self):
        self.memory.close()
        self.path.unlink()


def left():
    return sorted(opened.iterdir()) if opened.exists() else []


def step(path):
    return 'files.open', {'uri': GLib.filename_to_uri(str(path))}


def review(path):
    shown, = launcher.describe(step(path))
    return shown


def run(path, shown):
    """The result, and the file and type that the app got."""
    result, = json.loads(launcher.plan(step(path), files=[shown['file']]).result())
    calls = desktop.take()
    assert len(calls) == (result['state'] == 'done'), (result, calls)
    if calls:
        (method, uri, kind, _), = calls
        assert method == 'OpenFile', calls
        return result, GLib.filename_from_uri(uri)[0], kind
    return result, None, None


def check_swap():
    """What the person saw opens, or nothing."""
    for where in (shared, workspace / 'tree'):
        report = Report(where / 'report')
        for _ in range(20):
            shown = review(report.path)
            before, copies = report.path.stat(), left()
            report.become(PAGE)
            if report.path.stat() == before:
                break
            report.become(PDF)      # The disk had just stored the page
        else:
            raise AssertionError('Every swap leaves a trace, so this proves little')
        result, path, _ = run(report.path, shown)
        assert (result.get('error'), result.get('message')) == ('not-found', CHANGED), (result, path)
        assert left() == copies, 'A refused file left a copy'
        assert shown.get('warning') == COPY, shown

        # Unchanged, the app gets a copy that nothing reaches any more.
        report.become(PDF)
        shown = review(report.path)
        result, path, kind = run(report.path, shown)
        assert result['state'] == 'done' and kind == 'application/pdf', result
        report.become(PAGE)
        with open(path, 'rb') as file:
            assert file.read() == PDF.ljust(SIZE, b' ')
        mode = stat.S_IMODE(os.stat(path).st_mode), stat.S_IMODE(os.stat(os.path.dirname(path)).st_mode)
        assert mode == (0o400, 0o700) and os.path.basename(path) == 'report', (path, mode)
        assert path.startswith(str(opened)), path
        report.close()


def check_flipping():
    """Changing it all the time never makes the content and the app differ."""
    report, stop, outcomes = Report(shared / 'report'), threading.Event(), set()

    def flip():
        while not stop.is_set():
            for start in (PAGE, PDF):
                report.become(start)
                time.sleep(.004)
    thread = threading.Thread(target=flip)
    thread.start()
    try:
        for _ in range(25):
            result, path, kind = run(report.path, review(report.path))
            outcomes.add(result['state'])
            if path:
                with open(path, 'rb') as file:
                    start = file.read(64)
                assert start.startswith({'application/pdf': PDF, 'text/html': PAGE}[kind]), (kind, start)
    finally:
        stop.set()
        thread.join()
    assert outcomes <= {'done', 'failed'}
    report.close()


def check_ways_out():
    """A file that left the shared folder, while the agent still holds it."""
    report = Report(shared / 'report')
    report.path = report.path.rename(documents / 'moved')
    assert review(report.path).get('warning') == COPY
    report.memory.close()
    assert 'warning' not in review(report.path), 'Nobody can change it any more'
    os.link(report.path, shared / 'second name')
    assert review(report.path).get('warning') == COPY
    (shared / 'second name').unlink()
    report.path.unlink()


def check_others():
    """All other files open as they are, whatever their size."""
    plain, big = documents / 'plain', documents / 'big'
    plain.write_bytes(PDF)
    big.write_bytes(PDF)
    os.truncate(big, 300 << 20)
    for path in (plain, big):
        shown = review(path)
        assert 'warning' not in shown, shown
        assert run(path, shown)[1:] == (str(path), 'application/pdf')
    # From a shared folder it is too large to copy, and the person hears so at once.
    os.rename(big, shared / 'big')
    text = json.dumps([{'action': 'files.open', 'arguments': step(shared / 'big')[1]}])
    call = launcher.method('Describe', '(s)', text)
    assert call.error() == 'Denied'
    (shared / 'big').unlink()

    # In doubt, a copy. A workspace without shared folders changes nothing.
    for other, copied in [({'version': 2}, True), ({'write': 'all'}, True), ({}, False)]:
        policy(**other)
        assert (review(plain).get('warning') == COPY) == copied, other
    policy(shared)


def check_agent():
    """The dialog for an agent's own request says so, too."""
    agent = Client('workspace:ui')
    path = shared / 'mine.pdf'
    path.write_bytes(PDF)
    assert agent.call('files.open', step(path)[1]) == {}
    (*_, rows), _ = desktop.wait_for_prompt()
    assert dict(rows) == {'File': '~/Shared/mine.pdf', 'Opens': 'A read-only copy'}, rows
    (_, uri, kind, focus), = desktop.take()
    assert opened.as_uri() in uri and (kind, focus) == ('application/pdf', False)
    # Copies go after a day.
    old, new = (opened / name for name in ('old', 'new'))
    for folder in (old, new):
        folder.mkdir()
        (folder / 'file').write_text('x')
    os.utime(old, (time.time() - 90_000,) * 2)
    run(path, review(path))
    assert not old.exists() and new.exists()


policy(shared)
with Broker():
    for check in [check_swap, check_flipping, check_ways_out, check_others, check_agent]:
        check()
        print(f'Swap PASS on {os.environ["SWAP_ON"]}', check.__name__.removeprefix('check_'))
