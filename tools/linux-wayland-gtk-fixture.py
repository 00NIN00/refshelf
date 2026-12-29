#!/usr/bin/env python3
"""Disposable CI GTK receive-only native Wayland clipboard fixture."""
import base64
import json
import os
import pathlib
import stat
import sys

# No display or clipboard connection before proving this is the private CI harness.
mode = sys.argv[1] if len(sys.argv) == 2 else ''
if (mode not in ('files', 'pixels') or os.environ.get('CI') != 'true'
        or os.environ.get('GITHUB_ACTIONS') != 'true'
        or os.environ.get('REFSHELF_TEST_WAYLAND') != 'disposable-weston'
        or os.environ.get('REFSHELF_WAYLAND_MODE') != 'nested-gtk'
        or os.environ.get('GDK_BACKEND') != 'wayland'
        or os.environ.get('DISPLAY') or os.environ.get('WAYLAND_SOCKET')
        or os.environ.get('WAYLAND_DISPLAY') != 'refshelf-ci-wayland'):
    raise SystemExit('Refusing to access a non-disposable Wayland clipboard')
base = pathlib.Path(os.environ['REFSHELF_WAYLAND_TMP'])
runtime = pathlib.Path(os.environ['XDG_RUNTIME_DIR'])
if (base.resolve().parent != pathlib.Path(os.environ['RUNNER_TEMP']).resolve()
        or not base.name.startswith('refshelf-wayland-nested-gtk.')
        or runtime != base / 'runtime'):
    raise SystemExit('Invalid private XDG runtime directory')
for directory in (base, runtime):
    info = directory.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
        raise SystemExit('Wayland fixture directory must be private')
info = (runtime / 'refshelf-ci-wayland').lstat()
if not stat.S_ISSOCK(info.st_mode) or info.st_uid != os.getuid():
    raise SystemExit('Private Wayland socket missing')

import gi  # pylint: disable=wrong-import-position
gi.require_version('Gtk', '3.0')
from gi.repository import Gdk, GLib, Gtk  # pylint: disable=wrong-import-position

Gtk.init([])
display = Gdk.Display.get_default()
backend = display.__gtype__.name if display is not None else ''
if backend != 'GdkWaylandDisplay':
    raise SystemExit(f'Expected native Wayland GTK, got {backend}')

window = Gtk.Window(title='RefShelf synthetic clipboard fixture')
window.set_default_size(360, 160)
window.add(Gtk.Label(label='Synthetic CI clipboard receive-only fixture'))
clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
result = None
error = 'GTK client never received a focused Wayland selection'
requested = False


def finish(value=None, reason=None):
    global result, error
    result, error = value, reason
    Gtk.main_quit()


def receive_files(unused_clipboard, uris, unused_data):
    if not uris:
        finish(reason='GTK received no file URIs')
        return
    finish({'backend': backend, 'uris': list(uris)})


def receive_pixels(unused_clipboard, pixbuf, unused_data):
    if pixbuf is None:
        finish(reason='GTK received no image')
        return
    ok, encoded = pixbuf.save_to_bufferv('png', [], [])
    if not ok:
        finish(reason='GTK could not encode selected image')
        return
    finish({'backend': backend, 'png': base64.b64encode(encoded).decode('ascii')})


def maybe_request():
    global requested
    if requested:
        return False
    if not window.is_active():
        return True
    requested = True
    if mode == 'files':
        clipboard.request_uris(receive_files, None)
    else:
        clipboard.request_image(receive_pixels, None)
    return False


def timed_out():
    finish(reason='GTK Wayland clipboard focus/selection timed out')
    return False


window.connect('destroy', lambda *_: finish(reason='GTK fixture window closed'))
window.show_all()
window.present()
GLib.timeout_add(100, maybe_request)
GLib.timeout_add_seconds(12, timed_out)
Gtk.main()
if result is None:
    raise SystemExit(error)
print(json.dumps(result, ensure_ascii=False))
