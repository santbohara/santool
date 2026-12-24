#!/usr/bin/python3
"""Plays the part of the desktop's tray on a private bus. Usage: traytest.py TARGET_FOLDER"""
import subprocess, sys, time
from gi.repository import Gio, GLib
T = sys.argv[1]
XML = """<node><interface name="org.kde.StatusNotifierWatcher"><method name="RegisterStatusNotifierItem"><arg type="s" direction="in"/></method>
<method name="RegisterStatusNotifierHost"><arg type="s" direction="in"/></method><property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
<property name="ProtocolVersion" type="i" access="read"/><property name="RegisteredStatusNotifierItems" type="as" access="read"/>
<signal name="StatusNotifierHostRegistered"/></interface></node>"""
bus = Gio.bus_get_sync(Gio.BusType.SESSION); items = []; ctx = GLib.MainContext.default()
def call(c, sender, path, iface, m, args, inv):
    if m == "RegisterStatusNotifierItem": items.append(sender)
    inv.return_value(None)
prop = lambda c, s, p, i, n: GLib.Variant("b", True) if n.startswith("Is") else GLib.Variant("i", 0) if n[0] == "P" else GLib.Variant("as", [])
bus.register_object("/StatusNotifierWatcher", Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0], call, prop, None)
Gio.bus_own_name_on_connection(bus, "org.kde.StatusNotifierWatcher", 0, None, None)
def spin(f, s=12):
    end = time.time() + s
    while time.time() < end:
        while ctx.iteration(False): pass
        if f(): return True
        time.sleep(0.03)
    return False
def ask(name, path, iface, m, args=None): return bus.call_sync(name, path, iface, m, args, None, 0, 3000, None)
def sni(m): ask(items[-1], "/StatusNotifierItem", "org.kde.StatusNotifierItem", m, GLib.Variant("(ii)", (0, 0)))
def check(ok, what): print(("ok: " if ok else "FAILED: ") + what, flush=True)

log = open("/dev/stdout", "w"); out = subprocess.Popen([f"{T}/examples/tray"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
import os; os.set_blocking(out.stdout.fileno(), False); text = ""
def has(s):
    global text
    try: text += out.stdout.read() or ""
    except (TypeError, BlockingIOError): pass
    return s in text
check(spin(lambda: has("click")), "window hid on close")
sni("Activate"); check(spin(lambda: has("done")), "tray click shows the window"); print(text, end="", flush=True)
spin(lambda: out.poll() is not None)

# The real program: one window only, stays alive in the tray, quits on request.
items.clear(); exe = f"{T}/santool"
err = open("/tmp/santool-traytest.err" if len(sys.argv) < 3 else sys.argv[2], "w+"); p = subprocess.Popen([exe], stderr=err)
check(spin(lambda: bool(items)), "real program shows a tray icon")
get = lambda n: ask(items[-1], "/StatusNotifierItem", "org.freedesktop.DBus.Properties", "Get", GLib.Variant("(ss)", ("org.kde.StatusNotifierItem", n))).unpack()[0]
print("   icon:", get("IconName"), "| title:", get("Title"), "| pixels:", [i[:2] for i in get("IconPixmap")])
for args in ([], ["gui", "jwt"], ["toggle"], ["gui", "--hidden"]):
    t = time.time(); r = subprocess.run([exe, *args], timeout=8, stderr=subprocess.DEVNULL).returncode
    check(r == 0 and p.poll() is None, f"second start {args} hands over in {time.time()-t:.1f} s")
act = lambda n: ask("local.Santool", "/local/Santool", "org.gtk.Actions", "Activate", GLib.Variant("(sava{sv})", (n, [], {})))
for step in ("show", "close", "show", "close"):
    act(step); spin(lambda: False, 1.5); print("   after", step, "->", p.poll(), flush=True)
    if p.poll() is not None: break
check(p.poll() is None, "still running in the tray after closing")
if p.poll() is not None:
    err.seek(0); sys.exit(f"exit code {p.returncode}\n{err.read()}")
act("quit"); check(spin(lambda: p.poll() is not None, 5) and p.returncode == 0, "quits cleanly")
