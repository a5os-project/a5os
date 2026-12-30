"""Stand-ins for GDM and logind on the private test bus.

org.a5os.LockTest sends logind's signals and reports what Shell told logind.
"""
import os
import select

from gi.repository import Gio, GLib

NODE = Gio.DBusNodeInfo.new_for_xml("""<node>
<interface name='org.gnome.DisplayManager.Manager'>
<property name='Version' type='s' access='read'/>
</interface>
<interface name='org.freedesktop.login1.Manager'>
<method name='GetSession'><arg type='s' direction='in'/><arg type='o' direction='out'/></method>
<method name='GetUser'><arg type='u' direction='in'/><arg type='o' direction='out'/></method>
<method name='ListSessions'><arg type='a(susso)' direction='out'/></method>
<method name='Inhibit'><arg type='s' direction='in'/><arg type='s' direction='in'/>
<arg type='s' direction='in'/><arg type='s' direction='in'/><arg type='h' direction='out'/></method>
<signal name='PrepareForSleep'><arg type='b'/></signal>
</interface>
<interface name='org.freedesktop.login1.Session'>
<method name='SetLockedHint'><arg type='b' direction='in'/></method>
<signal name='Lock'/><signal name='Unlock'/>
<property name='Id' type='s' access='read'/>
<property name='Active' type='b' access='read'/>
<property name='State' type='s' access='read'/>
</interface>
<interface name='org.a5os.LockTest'>
<method name='Send'><arg type='s' direction='in'/><arg type='b' direction='in'/></method>
<method name='State'><arg type='b' direction='out'/><arg type='b' direction='out'/></method>
</interface></node>""")
MANAGER, SESSION = '/org/freedesktop/login1', '/org/freedesktop/login1/session/_31'
PROPERTIES = {'Version': GLib.Variant('s', '51.0'), 'Id': GLib.Variant('s', '1'),
              'Active': GLib.Variant('b', True), 'State': GLib.Variant('s', 'active')}
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
hint = False
inhibitors = []


def held():
    # The caller has closed its end once ours reports a hangup.
    poll = select.poll()
    for fd in inhibitors:
        poll.register(fd, 0)
    return len(inhibitors) > len(poll.poll(0))


def call(_bus, _sender, _path, _interface, method, arguments, invocation):
    global hint
    result = None
    if method in ('GetSession', 'GetUser'):
        result = GLib.Variant('(o)', (SESSION,))
    elif method == 'ListSessions':
        result = GLib.Variant('(a(susso))', ([],))
    elif method == 'Inhibit':
        ours, theirs = os.pipe()
        inhibitors.append(ours)
        fds = Gio.UnixFDList.new()
        index = fds.append(theirs)
        os.close(theirs)
        invocation.return_value_with_unix_fd_list(GLib.Variant('(h)', (index,)), fds)
        return
    elif method == 'SetLockedHint':
        hint, = arguments.unpack()
    elif method == 'Send':
        name, value = arguments.unpack()
        path, interface = (MANAGER, 'Manager') if name == 'PrepareForSleep' else (SESSION, 'Session')
        payload = GLib.Variant('(b)', (value,)) if interface == 'Manager' else None
        bus.emit_signal(None, path, f'org.freedesktop.login1.{interface}', name, payload)
    elif method == 'State':
        result = GLib.Variant('(bb)', (hint, held()))
    invocation.return_value(result)


def read(_bus, _sender, _path, _interface, name):
    return PROPERTIES[name]


for path, name in (('/org/gnome/DisplayManager/Manager', 'org.gnome.DisplayManager.Manager'),
                   (MANAGER, 'org.freedesktop.login1.Manager'),
                   (SESSION, 'org.freedesktop.login1.Session'),
                   (f'{MANAGER}/session/auto', 'org.freedesktop.login1.Session'),
                   ('/test', 'org.a5os.LockTest')):
    bus.register_object(path, NODE.lookup_interface(name), call, read, None)
Gio.bus_own_name_on_connection(bus, 'org.freedesktop.login1', Gio.BusNameOwnerFlags.NONE, None, None)
Gio.bus_own_name_on_connection(bus, 'org.gnome.DisplayManager', Gio.BusNameOwnerFlags.NONE,
                               lambda *_: print('ready', flush=True), None)
GLib.MainLoop().run()
