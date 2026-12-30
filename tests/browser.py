"""Follow links and press the browser shortcut. Started by tests/browser.sh."""
import json
from pathlib import Path
import subprocess
import time

from gi.repository import Gio, GLib
from keys import Keys

SHIFT = 0xffe1
HOME = Path.home()
OPENED = HOME.parent / 'opened'
APPS = HOME / '.local/share/applications'
CHOICE = HOME / '.config/mimeapps.list'
PAGE = HOME / 'page.html'
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
keys = Keys()


def shell(script):
    done, value = bus.call_sync('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell', 'Eval',
                                GLib.Variant('(s)', (script,)), None, 0, 5000, None).unpack()
    assert done, value
    return json.loads(value) if value else None


def windows():
    return shell("global.get_window_actors().map(a => a.meta_window.get_title())")


def until(condition, message):
    end = time.monotonic() + 10
    while not (value := condition()):
        assert time.monotonic() < end, f'{message}. Windows: {windows()}'
        time.sleep(.05)
    return value


def shortcut(key):
    for code in (keys.SUPER, SHIFT):
        keys.send(code, True)
    keys.tap(key)
    for code in (SHIFT, keys.SUPER):
        keys.send(code, False)


def link(target):
    subprocess.run(['gio', 'open', target], check=True, timeout=10)


# The A5OS dock launches a pin like this. It shows only pins that resolve.
PIN = '''from gi.repository import GioUnix
app = GioUnix.DesktopAppInfo.new('org.chromium.Chromium.desktop')
assert app.should_show()
app.launch_uris([], None)'''
WAYS = {'Super+Shift+B': lambda: shortcut(ord('b')), 'Super+Shift+Enter': lambda: shortcut(keys.ENTER),
        'a link': lambda: link('https://example.org/a?b=c'), 'an HTML file': lambda: link(PAGE.as_uri()),
        'the dock pin': lambda: subprocess.run(['/usr/bin/python3', '-Ic', PIN], check=True, timeout=10)}


def offers(account):
    for name, act in WAYS.items():
        act()
        until(lambda: shell('global.display.focus_window?.get_title() ?? ""') == 'Web Browser',
              f'{account}: {name} did not lead to the offer')
        if name == 'a link':
            time.sleep(1)
            path = HOME / 'offer.png'
            bus.call_sync('org.gnome.Shell', '/org/gnome/Shell/Screenshot', 'org.gnome.Shell.Screenshot', 'Screenshot',
                          GLib.Variant('(bbs)', (False, False, str(path))), None, 0, 5000, None)
        keys.tap(keys.ESC)
        until(lambda: 'Web Browser' not in windows(), f'{account}: Escape did not close the offer')
        assert not OPENED.exists(), OPENED.read_text()
    print(f'PASS {account}: {", ".join(WAYS)} lead to the offer.')


def opens(account, browser):
    for name, act in WAYS.items():
        OPENED.unlink(missing_ok=True)
        act()
        text = until(lambda: OPENED.exists() and OPENED.read_text(), f'{account}: {name} opened nothing')
        assert text.split()[0] == browser, (account, name, text)
        assert {'a link': 'https://example.org/a?b=c', 'an HTML file': 'page.html'}.get(name, '') in text, text
        assert 'Web Browser' not in windows()
    OPENED.unlink()
    print(f'PASS {account}: {", ".join(WAYS)} open {browser}.')


def install(name, categories):
    (APPS / f'org.example.{name}.desktop').write_text(
        f'[Desktop Entry]\nType=Application\nName={name}\nCategories={categories}\n'
        f'Exec=sh -c "echo {name} \\\\$* >>{OPENED}" sh %U\nMimeType=x-scheme-handler/http;x-scheme-handler/https;text/html;\n')
    # As every package or Flatpak installation does.
    subprocess.run(['update-desktop-database', str(APPS)], check=True)
    until(lambda: shell(f"!!imports.gi.Shell.AppSystem.get_default().lookup_app('org.example.{name}.desktop')"), name)


APPS.mkdir(parents=True)
CHOICE.parent.mkdir(exist_ok=True)
PAGE.write_text('<title>Test</title>')
favorites = Gio.Settings.new('org.gnome.shell').get_strv('favorite-apps')
assert favorites[0] == 'org.chromium.Chromium.desktop', favorites
# Shell accepts shortcuts when its start is complete.
until(lambda: shell('Main.actionMode') == 1, 'Shell did not finish starting')
# The first event only creates the virtual keyboard.
keys.tap(SHIFT)
time.sleep(1)
try:
    offers('Fresh account')
    # An app that only accepts links is no browser.
    install('Downloader', 'Network;')
    offers('Account with a download tool')
    install('Firefox', 'Network;WebBrowser;')
    opens('Account with another browser', 'Firefox')
    CHOICE.write_text('[Default Applications]\n' + ''.join(
        f'{kind}=org.example.Downloader.desktop\n' for kind in ('x-scheme-handler/http', 'x-scheme-handler/https', 'text/html')))
    opens('Account with its own choice', 'Downloader')
    # Installing Chromium takes effect in the running session.
    CHOICE.unlink()
    subprocess.run(['flatpak', 'install'], check=True)
    until(lambda: shell("imports.gi.Shell.AppSystem.get_default().lookup_app("
                        "'org.chromium.Chromium.desktop').get_name()") == 'Chromium', 'Shell kept the old launcher')
    opens('After installing Chromium', 'chromium')
    CHOICE.write_text('[Default Applications]\nx-scheme-handler/https=org.example.Firefox.desktop\n')
    link('https://example.org/')
    assert until(lambda: OPENED.exists() and OPENED.read_text(), 'No link').startswith('Firefox ')
    print('PASS A personal choice stays after installing Chromium.')
finally:
    keys.stop()
