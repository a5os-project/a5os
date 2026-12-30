"""Git attacks in both directions, then export, put and remove."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess

from fixture import fixture, git, refused


def digest(folder):
    """Names, links, modes and contents of everything below a folder."""
    result = hashlib.sha256()
    for path in sorted(Path(folder).rglob('*')):
        result.update(f'{path} {path.lstat().st_mode}'.encode())
        if path.is_symlink():
            result.update(os.readlink(path).encode())
        elif path.is_file():
            result.update(path.read_bytes())
    return result.hexdigest()


def repository(test, effect):
    source = test.home / 'Projects/demo'
    source.mkdir(parents=True)
    git(source, 'init', '-q', '-b', 'main')
    (source / 'file').write_text('one\n')
    (source / '.gitattributes').write_text('*.txt filter=run\n')
    (source / 'note.txt').write_text('note\n')
    git(source, 'add', '.')
    git(source, 'commit', '-qm', 'First')
    git(source, 'tag', 'v1')
    git(source, 'branch', 'other')
    for hook in ('post-checkout', 'reference-transaction', 'post-merge', 'pre-auto-gc'):
        path = source / '.git/hooks' / hook
        path.parent.mkdir(exist_ok=True)
        path.write_text(f'#!/bin/sh\ntouch {effect}\n')
        path.chmod(0o755)
    git(source, 'config', 'filter.run.smudge', f'touch {effect}; cat')
    git(source, 'config', 'user.name', 'Person')
    git(source, 'config', 'user.email', 'person@example.invalid')
    (source / 'file').write_text('uncommitted\n')
    # The filter and hooks do run when Git checks files out here.
    git(source, 'worktree', 'add', '-q', test.top / 'control', 'v1')
    assert effect.exists()
    git(source, 'worktree', 'remove', '--force', test.top / 'control')
    effect.unlink()
    return source


def source_attacks(test, source, effect):
    before = digest(source)
    script = f'''
        cd {source} || exit 9
        echo planted > .git/config; mkdir -p .git/hooks; echo planted > .git/hooks/post-merge
        mv .git .moved; mkdir -p .git/refs/heads; echo planted > .git/refs/heads/main
        rm -rf .moved/objects/*; echo planted > .moved/objects/planted
        chmod -R u+w .moved/objects; find .moved/objects -type f -exec sh -c 'echo x >> "$1"' - {{}} \\;
        rm -rf .git; mv .moved .git
        cd ~/Agents/sandboxes/fix/tree && git push {source} HEAD:refs/heads/main; true'''
    assert test.inside('fix', script)[0] == 0
    assert digest(source) == before, 'The source repository changed'
    copy = test.top / 'copy'
    shutil.copytree(source, copy, symlinks=True)
    subprocess.run(['bash', '-c', script.replace(str(source), str(copy)).split('cd ~')[0]], check=True,
                   capture_output=True, env=test.env)
    assert digest(copy) != digest(source) and (copy / '.git/config').read_text() == 'planted\n'
    assert not effect.exists()


def host_attacks(test, source, effect):
    """The copy's configuration runs commands, so host Git must never read it."""
    tree = test.store('fix') / 'tree'
    code, output = test.inside('fix', f'''
        cd ~/Agents/sandboxes/fix/tree
        git config core.fsmonitor 'touch {effect}; false'; git config core.hooksPath {tree}/hooks
        git config core.pager 'touch {effect}'; git config uploadpack.packObjectsHook 'touch {effect}'
        mkdir hooks; printf '#!/bin/sh\\ntouch {effect}\\n' > hooks/post-checkout; chmod +x hooks/*''')
    assert code == 0, output
    test.agent('sandbox', 'export', 'fix')
    test.agent('sandbox', 'show', 'fix')
    assert not effect.exists(), 'Host Git used the copy'
    subprocess.run(['git', '-C', tree, 'status'], env=test.env, capture_output=True)
    assert effect.exists(), 'The attack should work on a person who runs Git in the copy'
    effect.unlink()
    assert test.inside('fix', '''cd ~/Agents/sandboxes/fix/tree
        git config --unset core.fsmonitor; git config --unset core.hooksPath; rm -r hooks''')[0] == 0


def bad_objects(test, source, effect):
    """An entry named .git would become a repository's configuration at checkout."""
    code, output = test.inside('fix', '''
        cd ~/Agents/sandboxes/fix/tree; good=$(git rev-parse HEAD)
        blob=$(echo planted | git hash-object -w --stdin)
        inner=$(printf '100644 blob %s\\tconfig\\n' "$blob" | git mktree)
        outer=$(printf '040000 tree %s\\t.git\\n' "$inner" | git mktree)
        echo "$good" > ~/good; git update-ref refs/heads/agent/fix "$(git commit-tree -m bad -p HEAD "$outer")"
        git bundle create ~/bad.bundle "$good"..agent/fix''')
    assert code == 0, output
    refused(test.agent('sandbox', 'export', 'fix', check=False), 'Git refused the export')
    # Without the check, Git takes the same commit. This also runs the source's hooks.
    assert not effect.exists()
    git(source, 'fetch', '-q', test.store('fix') / 'home/bad.bundle', 'agent/fix:refs/heads/control')
    git(source, 'update-ref', '-d', 'refs/heads/control')
    git(source, 'prune')
    effect.unlink()
    assert test.inside('fix', 'cd ~/Agents/sandboxes/fix/tree; git update-ref refs/heads/agent/fix $(cat ~/good)')[0] == 0
    # A git that prints something else must not become a branch either.
    for fake in ('echo not a bundle', 'echo ../../x', 'head -c 100000 /dev/zero', 'exit 3'):
        test.inside('fix', f'mkdir -p ~/.local/bin; printf "#!/bin/sh\\n{fake}\\n" > ~/.local/bin/git; chmod +x ~/.local/bin/git')
        result = test.agent('sandbox', 'export', 'fix', check=False)
        assert result.returncode, (fake, result.stdout)
    test.inside('fix', 'rm ~/.local/bin/git')
    assert 'control' not in git(source, 'branch', '--list')


def files(test, victim):
    private = test.store('fix') / 'home'
    (test.home / 'input.txt').write_text('for you')
    test.agent('sandbox', 'put', 'fix', test.home / 'input.txt')
    assert (private / 'inbox/input.txt').read_text() == 'for you'
    code, output = test.inside('fix', f'''cd ~; rm -r inbox; ln -s {victim} inbox
        mkdir -p outbox/sub; echo data > outbox/sub/run.sh; chmod +x outbox/sub/run.sh
        ln -s {test.home}/secret outbox/link; ln -s /etc/passwd outbox/passwd; mkfifo outbox/pipe''')
    assert code == 0, output
    assert test.agent('sandbox', 'put', 'fix', test.home / 'input.txt', check=False).returncode
    assert [p.name for p in victim.iterdir()] == ['keep']
    target = test.home / 'result'
    test.agent('sandbox', 'export', 'fix', '--files', target)
    assert [str(p.relative_to(target)) for p in target.rglob('*') if p.is_file()] == ['sub/run.sh']
    assert not (target / 'sub/run.sh').stat().st_mode & 0o111
    refused(test.agent('sandbox', 'export', 'fix', '--files', test.home, check=False), 'empty folder')


def main():
    with fixture() as test:
        effect, victim = test.top / 'effect', test.top / 'victim'
        victim.mkdir()
        (victim / 'keep').write_text('keep')
        (test.home / 'secret').write_text('secret')
        source = repository(test, effect)
        test.start('fix', '--network', 'offline', cwd=source)
        assert not effect.exists(), 'Starting ran a filter or hook on the host'
        base = git(source, 'rev-parse', 'HEAD')
        assert git(source, 'rev-parse', 'refs/a5os/sandbox/fix') == base
        assert 'copy of ~/Projects/demo at ' + base[:7] in test.agent('sandbox', 'show', 'fix').stdout.decode()

        code, output = test.inside('fix', '''cd ~/Agents/sandboxes/fix/tree
            git branch --show-current; cat file note.txt; git remote; git describe --tags; git status --porcelain
            echo two > file; git commit -qam Second; echo three > file; git commit -qam Third; git log -1 --format=%an''')
        assert code == 0 and output.split() == ['agent/fix', 'one', 'note', 'v1', 'Person'], output

        host_attacks(test, source, effect)
        assert git(source, 'log', '--format=%s', 'agent/fix').split() == ['Third', 'Second', 'First']
        assert b'Nothing new' in test.agent('sandbox', 'export', 'fix').stdout
        source_attacks(test, source, effect)
        first = git(source, 'rev-parse', 'agent/fix')
        bad_objects(test, source, effect)
        files(test, victim)
        test.inside('fix', r'''cd ~/Agents/sandboxes/fix/tree; echo four > file
            git commit -qam "$(printf 'Four\033]0;planted\007')"; echo five > file''')
        test.stop('fix')

        # A stopped workspace exports from a short sandbox of its own.
        result = test.agent('sandbox', 'export', 'fix')
        assert b'agent/fix-2' in result.stdout and b'1 uncommitted' in result.stderr
        assert git(source, 'rev-parse', 'agent/fix') == first
        test.start('fix')
        assert test.inside('fix', 'cat ~/Agents/sandboxes/fix/tree/file')[1] == 'five\n'
        test.inside('fix', rf'''cd ~/Agents/sandboxes/fix/tree
            git checkout -qb hidden; git commit -qam "$(printf 'Left\033]0;planted\007')"
            ln -s {victim} ~/gone; mkdir -p ~/locked/deep; chmod 0 ~/locked''')
        refused(test.agent('sandbox', 'remove', 'fix', check=False, input=b'fix\n'), 'Stop it first')
        test.stop('fix')
        kept = test.agent('sandbox', 'remove', 'fix', check=False, input=b'no\n')
        refused(kept, 'Nothing was deleted')
        assert b'Not exported' in kept.stdout and b'Left' in kept.stdout and b'\x1b' not in kept.stdout
        assert b'Third' not in kept.stdout and b'Four' not in kept.stdout
        test.agent('sandbox', 'remove', 'fix', input=b'fix\n')
        assert not test.store('fix').exists() and (victim / 'keep').read_text() == 'keep'
        assert not git(source, 'for-each-ref', 'refs/a5os')
        assert not effect.exists()
    print('Git copies, exports and removal stay contained.')


main()
