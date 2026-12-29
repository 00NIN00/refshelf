#!/usr/bin/env python3
"""Real GTK3 Wayland URI drag source and sink, disposable CI only."""
import json
import os
import pathlib
import re
import stat
import sys

def refuse(message):
    raise SystemExit(message)

niri = (os.getenv('REFSHELF_TEST_NIRI') == 'disposable-niri'
        and os.getenv('REFSHELF_NIRI_EXCHANGE') == 'dnd'
        and os.getenv('REFSHELF_WAYLAND_MODE') == 'niri')
sway = (os.getenv('REFSHELF_TEST_WAYLAND') == 'disposable-sway'
        and os.getenv('REFSHELF_TEST_DND') == 'disposable-sway-pointer'
        and os.getenv('REFSHELF_WAYLAND_MODE') == 'sway')
if (len(sys.argv) != 2 or os.getuid() == 0 or os.getenv('CI') != 'true'
        or os.getenv('GITHUB_ACTIONS') != 'true'
        or niri == sway
        or os.getenv('GDK_BACKEND') != 'wayland'
        or os.getenv('DISPLAY') is not None or os.getenv('WAYLAND_SOCKET') is not None):
    refuse('Refusing non-disposable native drag fixture')
base = pathlib.Path(os.environ['REFSHELF_NIRI_TMP' if niri else 'REFSHELF_WAYLAND_TMP'])
runtime = pathlib.Path(os.environ['XDG_RUNTIME_DIR'])
if (base.resolve().parent != pathlib.Path(os.environ['RUNNER_TEMP']).resolve()
        or not re.fullmatch(r'refshelf-niri\.[A-Za-z0-9]{8}' if niri else r'refshelf-wayland-sway\.[A-Za-z0-9]{8}',base.name)
        or runtime != base / 'runtime'):
    refuse('Invalid private runtime')
for directory in (base, runtime):
    info = directory.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o700:
        refuse('Runtime not private')
display_name = os.environ.get('WAYLAND_DISPLAY','')
if not re.fullmatch(r'wayland-\d+',display_name):
    refuse('Invalid private Wayland display')
info = (runtime / display_name).lstat()
if not stat.S_ISSOCK(info.st_mode) or info.st_uid != os.getuid():
    refuse('Private Wayland socket missing')
source = pathlib.Path(sys.argv[1])
if not source.is_file() or source.is_symlink() or source.resolve().parent != (base/'fixtures').resolve():
    refuse('Input source must be a synthetic fixture')

import gi
gi.require_version('Gtk','3.0')
from gi.repository import Gdk, GLib, Gtk
GLib.set_prgname('refshelf-dnd-gtk')
Gtk.init([])
display = Gdk.Display.get_default()
if display is None or display.__gtype__.name != 'GdkWaylandDisplay':
    refuse('GTK is not a native Wayland client')

def emit(event, **fields):
    print(json.dumps({'event':event, **fields}),flush=True)

window=Gtk.Window(title='RefShelf synthetic GTK native drag')
window.set_decorated(False)
window.set_default_size(320 if niri else 360,720 if niri else 820)
# Keep a fixed client geometry before the first xdg configure; a late
# tiled-to-floating resize can retain the original maximized allocation.
window.set_size_request(320 if niri else 360,720 if niri else 820)
window.set_resizable(False)
box=Gtk.Box(orientation=Gtk.Orientation.VERTICAL,spacing=8)
window.add(box)
src=Gtk.EventBox()
src.add(Gtk.Label(label='Native URI drag source'))
dst=Gtk.EventBox()
dst.add(Gtk.Label(label='Native URI drop target'))
box.pack_start(src,True,True,0)
box.pack_start(dst,True,True,0)
targets=[Gtk.TargetEntry.new('text/uri-list',0,1)]
src.drag_source_set(Gdk.ModifierType.BUTTON1_MASK,targets,Gdk.DragAction.COPY)
dst.drag_dest_set(Gtk.DestDefaults.ALL,targets,Gdk.DragAction.COPY)

def data_get(_widget,_context,selection,_info,_time):
    selection.set_uris([source.as_uri()])
    emit('source-data',uris=[source.as_uri()])

def received(_widget,context,_x,_y,selection,_info,time):
    uris=selection.get_uris() or []
    success=bool(uris)
    action=int(context.get_selected_action())
    Gtk.drag_finish(context,success,False,time)
    emit('sink-data',uris=uris,success=success,action=action)

src.connect('drag-begin',lambda *_: emit('source-begin'))
src.connect('drag-data-get',data_get)
src.connect('drag-end',lambda *_: emit('source-end'))
dst.connect('drag-data-received',received)
window.connect('destroy',Gtk.main_quit)
last_layout=None

def rect(widget):
    xy=widget.translate_coordinates(window,0,0)
    if not xy or len(xy)<2:
        return None
    return {'x':xy[-2],'y':xy[-1],'width':widget.get_allocated_width(),'height':widget.get_allocated_height()}

def layout():
    global last_layout
    a,b=rect(src),rect(dst)
    if not a or not b:
        return True
    payload={'width':window.get_allocated_width(),'height':window.get_allocated_height(),'source':a,'sink':b}
    if payload != last_layout:
        last_layout=payload
        emit('layout',backend='GdkWaylandDisplay',pid=os.getpid(),**payload)
    return True

window.show_all()
GLib.timeout_add(100,layout)
GLib.timeout_add_seconds(180,lambda: (Gtk.main_quit(),False)[1])
Gtk.main()
