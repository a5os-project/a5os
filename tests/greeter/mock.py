from gi.repository import Gio, GLib
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
iface = Gio.DBusNodeInfo.new_for_xml("""<node>
<interface name='org.gnome.DisplayManager.Manager'>
<property name='Version' type='s' access='read'/>
</interface></node>""").interfaces[0]
bus.register_object('/org/gnome/DisplayManager/Manager', iface,None,lambda *_:GLib.Variant('s', '51.0'),None)
Gio.bus_own_name_on_connection(bus,'org.gnome.DisplayManager',Gio.BusNameOwnerFlags.NONE,lambda *_:print('ready',flush=True),None)
GLib.MainLoop().run()
