"""Portal fixture for an isolated dbus-run-session. Never captures the host."""
from pathlib import Path
import sys
import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

ROOT = "/org/freedesktop/portal/desktop"
KEYS = "org.freedesktop.portal.GlobalShortcuts"
SCREEN = "org.freedesktop.portal.Screenshot"


class Request(dbus.service.Object):
    @dbus.service.signal("org.freedesktop.portal.Request", signature="ua{sv}")
    def Response(self, status, results):
        pass


def reply(sender, options, result, status=0):
    path = f"{ROOT}/request/{sender[1:].replace('.', '_')}/{options['handle_token']}"
    request = Request(bus, path)
    GLib.timeout_add(50, request.Response, status, result)
    return dbus.ObjectPath(path)


class Desktop(dbus.service.Object):
    @dbus.service.method("org.freedesktop.DBus.Properties", in_signature="ss", out_signature="v")
    def Get(self, interface, key):
        return dbus.UInt32(2)

    @dbus.service.method(KEYS, in_signature="a{sv}", out_signature="o", sender_keyword="sender")
    def CreateSession(self, options, sender=None):
        self.session = f"{ROOT}/session/{sender[1:].replace('.', '_')}/{options['session_handle_token']}"
        return reply(sender, options, {"session_handle": self.session})

    @dbus.service.method(KEYS, in_signature="oa(sa{sv})sa{sv}", out_signature="o", sender_keyword="sender")
    def BindShortcuts(self, session, shortcuts, parent, options, sender=None):
        assert session == self.session
        assert {k for k, _ in shortcuts} == {"screen", "region", "ocr", "clipboard"}
        GLib.timeout_add(1200, self.Activated, session, "region", 0, {})
        return reply(sender, options, {})

    @dbus.service.signal(KEYS, signature="osta{sv}")
    def Activated(self, session, name, time, options):
        pass

    @dbus.service.method(SCREEN, in_signature="sa{sv}", out_signature="o", sender_keyword="sender")
    def Screenshot(self, parent, options, sender=None):
        print("Screenshot requested", flush=True)
        return reply(sender, options, {"uri": Path(sys.argv[1]).resolve().as_uri()})


DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.portal.Desktop", bus)
desktop = Desktop(bus, ROOT)
GLib.MainLoop().run()
