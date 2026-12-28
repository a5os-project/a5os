"""Private systemd manager fixture. The test only addresses the temporary bus."""
import os
from gi.repository import Gio, GLib

assert os.environ["DBUS_SESSION_BUS_ADDRESS"] == os.environ["DBUS_SYSTEM_BUS_ADDRESS"]
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
manager = Gio.DBusNodeInfo.new_for_xml("""
<node>
  <interface name="org.freedesktop.systemd1.Manager">
    <method name="ListUnitsByPatterns">
      <arg type="as" direction="in"/><arg type="as" direction="in"/>
      <arg type="a(ssssssouso)" direction="out"/>
    </method>
    <method name="StopUnit">
      <arg type="s" direction="in"/><arg type="s" direction="in"/>
      <arg type="o" direction="out"/>
    </method>
  </interface>
</node>
""")
running = True


def handle(_bus, _sender, _path, _interface, method, params, invocation):
    global running
    if method == "ListUnitsByPatterns":
        assert params.unpack() == ([], ["*.service"])
        status = ("active", "running") if running else ("inactive", "dead")
        unit = ("example.service", "Example service", "loaded", *status, "", "/", 0, "", "/")
        invocation.return_value(GLib.Variant("(a(ssssssouso))", ([unit],)))
    elif method == "StopUnit":
        assert params.unpack() == ("example.service", "fail")
        running = False
        print("stopped", flush=True)
        invocation.return_value(GLib.Variant("(o)", ("/job/1",)))


bus.register_object("/org/freedesktop/systemd1", manager.interfaces[0], handle)
Gio.bus_own_name_on_connection(bus, "org.freedesktop.systemd1", Gio.BusNameOwnerFlags.NONE)
GLib.MainLoop().run()
