"""Generate GNOME 51 Settings views from the target's installed resources."""
from pathlib import Path
import subprocess
import sys
import xml.etree.ElementTree as ET

ROOT = '/org/gnome/control-center'
BINARY = Path('/usr/bin/gnome-control-center')
REAL = BINARY.with_suffix('.gnome')
WRAPPER = Path('/usr/lib/a5os/settings')
DATA = Path('/usr/share/a5os/settings')
ABOUT = 'system/about/cc-about-page.ui'
DESKTOP = 'ubuntu/cc-ubuntu-panel.ui'


def find(node, query):
    element = node.find(query)
    if element is None:
        raise ValueError(f'Unsupported Settings template: {query}')
    return element


def about(ui):
    # Keep the original bound widgets alive for the hardware report and
    # diagnostics. Replace only the rows shown on the About page.
    for name, replacement in (
        ('os_logo', '''<object class="GtkLabel">
            <property name="label">&lt;b&gt;A&lt;span foreground="#f47745"&gt;5&lt;/span&gt;OS&lt;/b&gt;</property>
            <property name="use-markup">true</property>
            <attributes><attribute name="scale" value="2.9"/></attributes>
        </object>'''),
        ('os_name_row', '''<object class="AdwActionRow">
            <property name="title" translatable="yes">Operating System Name</property>
            <property name="subtitle">A5OS Horizon</property>
            <property name="subtitle-selectable">true</property>
            <style><class name="property"/></style>
        </object>'''),
    ):
        container = find(ui, f".//object[@id='{name}']/..")
        original = find(container, 'object')
        container.remove(original)
        ui.append(original)
        container.append(ET.fromstring(replacement))


def desktop(ui):
    # The Ubuntu extension switch hides the entire old dock group when
    # Ubuntu Dock is absent. Reuse its settings bindings independently.
    old = find(ui, ".//object[@id='dock_preferences_group']")
    page = find(ui, ".//object[@class='AdwPreferencesPage']")
    group = ET.fromstring('''<child><object class="AdwPreferencesGroup">
        <property name="title">A5OS Dock</property>
        <property name="description">Drag apps from search to pin them. Drag pinned apps to rearrange them.</property>
    </object></child>''')
    page.insert(0, group)
    target = find(group, 'object')
    for name in ('dock_autohide_switch', 'icon_size_scale'):
        row = next(child for child in old.findall('child')
                   if child.find(f".//object[@id='{name}']") is not None)
        widget = find(row, 'object')
        widget.remove(find(widget, "property[@name='sensitive']"))
        old.remove(row)
        target.append(row)
    target.append(ET.fromstring('''<child><object class="AdwComboRow">
        <property name="title" translatable="yes">Position on Screen</property>
        <property name="model" bind-source="dock_position_row" bind-property="model" bind-flags="sync-create"/>
        <property name="selected" bind-source="dock_position_row" bind-property="selected" bind-flags="bidirectional|sync-create"/>
    </object></child>'''))
    # Retain all template IDs for GNOME's callbacks, off the visible page.
    for obj in (old, find(ui, ".//object[@id='no_settings_view']")):
        parent = find(ui, f".//object[@id='{obj.get('id')}']/../..")
        parent.remove(find(parent, f"./child/object[@id='{obj.get('id')}']/.."))
        ui.append(obj)


def render(binary, dest):
    for path, customize in ((ABOUT, about), (DESKTOP, desktop)):
        data = subprocess.check_output(['/usr/bin/gresource', 'extract', binary, ROOT + '/' + path])
        ui = ET.fromstring(data)
        customize(ui)
        out = dest / path
        out.parent.mkdir(parents=True, exist_ok=True)
        tmp = out.with_suffix('.tmp')
        ET.ElementTree(ui).write(tmp, encoding='utf-8')
        tmp.replace(out)


def divert(action):
    subprocess.run(['/usr/bin/dpkg-divert', '--quiet', '--package', 'a5os-desktop',
                    '--divert', REAL, '--rename', action, BINARY], check=True)


def managed():
    owner = subprocess.check_output(['/usr/bin/dpkg-divert', '--listpackage', BINARY], text=True)
    return owner.strip() == 'a5os-desktop'


def configure():
    if REAL.exists() and not managed():
        sys.exit(f'Refusing to overwrite unrelated {REAL}')
    # Keep an unsupported upstream layout usable after an Ubuntu upgrade.
    try:
        render(REAL if REAL.exists() else BINARY, DATA)
    except (ValueError, StopIteration, ET.ParseError, subprocess.CalledProcessError) as error:
        print(f'Using stock Settings after a template change: {error}', file=sys.stderr)
        restore()
        return
    if not REAL.exists():
        divert('--add')
    if not BINARY.is_symlink() and not BINARY.exists():
        BINARY.symlink_to(WRAPPER)
    verify()


def restore():
    if not managed():
        return
    if not REAL.is_file():
        sys.exit('Stock Settings executable is missing. Reinstall gnome-control-center.')
    if BINARY.is_symlink() and BINARY.readlink() == WRAPPER:
        BINARY.unlink()
    divert('--remove')
    for path in (ABOUT, DESKTOP):
        out = DATA / path
        out.unlink(missing_ok=True)
        for directory in out.parents:
            if directory == DATA.parent or not directory.is_dir() or any(directory.iterdir()):
                break
            directory.rmdir()


def verify():
    if not (BINARY.is_symlink() and BINARY.readlink() == WRAPPER and REAL.is_file()
            and all((DATA / path).is_file() for path in (ABOUT, DESKTOP))):
        sys.exit('A5OS Settings integration unavailable.')


if __name__ == '__main__':
    {'configure': configure, 'restore': restore, 'verify': verify}[sys.argv[1]]()
