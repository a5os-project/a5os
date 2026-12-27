#!/usr/bin/python3
"""Private-bus fixtures for services.sh and isolated display captures."""
import os
import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

assert os.environ["DBUS_SYSTEM_BUS_ADDRESS"] == os.environ["DBUS_SESSION_BUS_ADDRESS"]
assert os.environ["GSETTINGS_BACKEND"] == "memory"
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
names = []
objects = []
method = dbus.service.method
path = dbus.ObjectPath
uint = dbus.UInt32
display = "org.gnome.Mutter.DisplayConfig"
nm = "org.freedesktop.NetworkManager"
color = "org.freedesktop.ColorManager"
accounts = "org.freedesktop.Accounts"
bluez = "org.bluez"
for name in [display, nm, color, accounts, bluez]:
    names.append(dbus.service.BusName(name, bus, do_not_queue=True))


def record(*args):
    print(*args, flush=True)


class Displays(dbus.service.Object):
    @method(display, out_signature="ua((ssss)a(siiddada{sv})a{sv})a(iiduba(ssss)a{sv})a{sv}")
    def GetCurrentState(self):
        monitors = []
        layout = []
        for i, (connector, name, width, height, scale) in enumerate([
            ("eDP-1", "Built-in Display", 2880, 1800, 1.5),
            ("DP-1", "Studio Display", 2560, 1440, 1.0),
        ]):
            spec = (connector, "A5", name, "")
            modes = [("native", width, height, 60., scale, [1., 1.25, 1.5, 2.], {"is-current": True}),
                     ("hd", 1920, 1080, 60., 1., [1., 2.], {})]
            monitors.append((spec, modes, {"display-name": name}))
            layout.append((i * 1920, 0, scale, 0, not i, [spec], {}))
        return 17, monitors, layout, {"layout-mode": uint(1)}

    @dbus.service.signal(display, signature="")
    def MonitorsChanged(self):
        record("MonitorsChanged")

    @method(display, in_signature="uua(iiduba(ssa{sv}))a{sv}")
    def ApplyMonitorsConfig(self, serial, method, layout, options):
        assert serial == 17 and method == 2 and len(layout) == 2
        record("ApplyMonitorsConfig", *(f"{x},{y},{s}" for x,y,s,*_ in layout))
        # Simulate Mutter returning to the original configuration.
        GLib.timeout_add(60, self.MonitorsChanged)


class Bluetooth(dbus.service.Object):
    paired = False

    @method("org.freedesktop.DBus.ObjectManager", out_signature="a{oa{sa{sv}}}")
    def GetManagedObjects(self):
        return {"/adapter": {bluez+".Adapter1": {"Powered": True}},
                "/headphones": {bluez+".Device1": {"Adapter": path("/adapter"),
                 "Alias": "Studio Headphones", "Address": "00:00:00:00:00:00",
                 "Paired": Bluetooth.paired, "Connected": False}}}

    @method(bluez+".Adapter1")
    def StartDiscovery(self):
        record("StartDiscovery")

    @method(bluez+".Adapter1")
    def StopDiscovery(self):
        record("StopDiscovery")

    @method(bluez+".Device1")
    def Pair(self):
        Bluetooth.paired = True
        record("Pair")


class Services(dbus.service.Object):
    active = False

    @method(accounts, in_signature="s", out_signature="o")
    def FindUserByName(self, user):
        return "/user"

    @method(accounts, out_signature="ao")
    def ListCachedUsers(self):
        return ["/user", "/guest"]

    @method(accounts+".User", in_signature="s")
    def SetRealName(self, name):
        record("SetRealName", name)

    @method(accounts+".User", in_signature="s")
    def SetLanguage(self, name):
        record("SetLanguage", name)

    @method(accounts+".User", in_signature="i")
    def SetAccountType(self, kind):
        record("SetAccountType", int(kind))

    @method(color, out_signature="ao")
    def GetDevices(self):
        return ["/monitor"]

    @method(color+".Device", in_signature="o")
    def MakeProfileDefault(self, profile):
        record("MakeProfileDefault", profile)

    @method(color+".Device", in_signature="b")
    def SetEnabled(self, enabled):
        record("SetEnabled", bool(enabled))
        raise dbus.exceptions.DBusException("Permission denied", name="org.freedesktop.DBus.Error.AccessDenied")

    @method(nm+".Settings", out_signature="ao")
    def ListConnections(self):
        return ["/profile", "/wifi"]

    @method(nm+".Settings.Connection", out_signature="a{sa{sv}}")
    def GetSettings(self):
        vpn = self.__dbus_object_path__ == "/profile"
        return {"connection": {"type": "vpn" if vpn else "802-11-wireless",
                               "id": "Office" if vpn else "Studio Wi-Fi"},
                "ipv4": {"method": "auto"}}

    @method(nm, in_signature="ooo", out_signature="o")
    def ActivateConnection(self, profile, device, ap):
        record("ActivateConnection", profile)
        Services.active = True
        return "/active"

    @method(nm, in_signature="o")
    def DeactivateConnection(self, active):
        record("DeactivateConnection", active)
        Services.active = False

    @method("org.freedesktop.DBus.Properties", in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        obj = self.__dbus_object_path__
        if interface == accounts+".User":
            return {"UserName": "alex" if obj == "/user" else "guest",
                    "RealName": "Alex" if obj == "/user" else "Guest",
                    "AccountType": dbus.Int32(int(obj == "/user")), "LocalAccount": True,
                    "SystemAccount": False, "Language": "en_US.UTF-8"}
        if interface == color+".Device":
            return {"Model": "Studio Display", "Enabled": True,
                    "Profiles": dbus.Array(["/srgb","/p3"], signature="o")}
        if interface == color+".Profile":
            return {"Title": "sRGB" if obj == "/srgb" else "Display P3"}
        if interface == nm:
            return {"ActiveConnections": dbus.Array(["/active"] if Services.active else [],signature="o")}
        if interface == nm+".Connection.Active":
            return {"Connection": path("/profile"), "State": uint(2)}
        return {}


objects.append(Displays(bus, "/org/gnome/Mutter/DisplayConfig"))
for obj in ["/", "/adapter", "/headphones"]:
    objects.append(Bluetooth(bus, obj))
for obj in ["/org/freedesktop/Accounts", "/user", "/guest", "/org/freedesktop/ColorManager",
            "/monitor", "/srgb", "/p3", "/org/freedesktop/NetworkManager",
            "/org/freedesktop/NetworkManager/Settings", "/profile", "/wifi", "/active"]:
    objects.append(Services(bus, obj))
record("ready")
GLib.MainLoop().run()
