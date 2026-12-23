'use strict';
// Test support only; never use these helpers for requested user files or sessions.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {fileURLToPath} = require('node:url');
const {deflateSync} = require('node:zlib');

function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}
function chunk(name, data) {
  const kind = Buffer.from(name, 'ascii');
  const length = Buffer.alloc(4), checksum = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  checksum.writeUInt32BE(crc32(Buffer.concat([kind, data])));
  return Buffer.concat([length, kind, data, checksum]);
}
function fixturePng(width, height, rgba) {
  assert.ok(Number.isInteger(width) && width > 0 && width <= 64 && Number.isInteger(height) && height > 0 && height <= 64);
  assert.ok(Array.isArray(rgba) && rgba.length === 4 && rgba.every(x => Number.isInteger(x) && x >= 0 && x <= 255));
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width); header.writeUInt32BE(height,4);
  header[8] = 8; header[9] = 6; // RGBA, no interlace.
  const stride = 1 + width * 4;
  const raw = Buffer.alloc(height * stride);
  for (let y=0;y<height;y++) for (let x=0;x<width;x++) Buffer.from(rgba).copy(raw, y*stride+1+x*4);
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',header),chunk('IDAT',deflateSync(raw)),chunk('IEND',Buffer.alloc(0))]);
}
function parseLocalUriList(text) {
  return text.split(/\r?\n/u).filter(line=>line && !line.startsWith('#')).map(line=>{
    assert.ok(/^file:\/\/\/[^/]/u.test(line) && !/[?#]/u.test(line), 'Expected only a local file URI');
    const encoded = line.slice('file://'.length);
    const parts = encoded.split('/').map(decodeURIComponent);
    assert.ok(parts.every(part=>part!=='.' && part!=='..' && !/[\x00/]/u.test(part)), 'Expected canonical path without escaped separators or dot components');
    return fileURLToPath(line);
  });
}
function validateEnvironment(env=process.env) {
  const sway=env.REFSHELF_WAYLAND_MODE==='sway';
  assert.ok(process.platform==='linux' && env.CI==='true' && env.GITHUB_ACTIONS==='true' && env.REFSHELF_TEST_WAYLAND===(sway?'disposable-sway':'disposable-weston'), 'Only disposable GitHub runner sessions are allowed');
  assert.ok(['headless','nested-cli','nested','nested-gtk','sway'].includes(env.REFSHELF_WAYLAND_MODE), 'Unknown test mode');
  assert.ok(!env.DISPLAY && !env.WAYLAND_SOCKET, 'Require native Wayland only; inherited DISPLAY/socket fd refused');
  const base = env.REFSHELF_WAYLAND_TMP;
  assert.ok(base && env.RUNNER_TEMP && path.isAbsolute(base) && path.isAbsolute(env.RUNNER_TEMP), 'Private test directory is required');
  const relative = path.relative(env.RUNNER_TEMP,base);
  assert.ok(/^refshelf-wayland-[a-z-]+\.[A-Za-z0-9]+$/u.test(relative) && fs.realpathSync(base)===base, 'Test directory must be newly allocated under RUNNER_TEMP');
  const runtime=path.join(base,'runtime');
  assert.equal(env.XDG_RUNTIME_DIR,runtime);
  assert.equal(env.HOME,path.join(base,'home'));
  assert.equal(env.XDG_CONFIG_HOME,path.join(base,'config'));
  assert.equal(env.XDG_DATA_HOME,path.join(base,'data'));
  assert.equal(env.XDG_CACHE_HOME,path.join(base,'cache'));
  assert.equal(env.TMPDIR,path.join(base,'tmp'));
  if(sway)assert.match(env.WAYLAND_DISPLAY||'',/^wayland-\d+$/u);
  else assert.equal(env.WAYLAND_DISPLAY,'refshelf-ci-wayland');
  assert.equal(env.XDG_SESSION_TYPE,'wayland');
  const uid=process.getuid();
  for (const p of [base,runtime,env.HOME,env.XDG_CONFIG_HOME,env.XDG_DATA_HOME,env.XDG_CACHE_HOME,env.TMPDIR]) {
    const s=fs.lstatSync(p);assert.ok(s.isDirectory() && s.uid===uid && (s.mode&0o777)===0o700, 'Test directory is not private');
  }
  const socket=fs.lstatSync(path.join(runtime,env.WAYLAND_DISPLAY));
  assert.ok(socket.isSocket()&&socket.uid===uid,'Private native Wayland socket is absent');
  if(sway){
    const match=/^sway-ipc\.(\d+)\.(\d+)\.sock$/u.exec(path.basename(env.SWAYSOCK||''));
    assert.ok(env.SWAYSOCK&&path.dirname(env.SWAYSOCK)===runtime&&match&&match[1]===String(uid)&&Number(match[2])>0,'Private Sway IPC socket required');
    const ipc=fs.lstatSync(env.SWAYSOCK);assert.ok(ipc.isSocket()&&ipc.uid===uid,'Sway IPC socket is not private');
  }
  assert.ok(env.DBUS_SESSION_BUS_ADDRESS && !env.DBUS_SESSION_BUS_ADDRESS.includes('autolaunch'), 'Private D-Bus session is required');
  if (env.REFSHELF_WAYLAND_MODE.startsWith('nested')) {
    assert.ok(/^:[0-9]+(?:\.[0-9]+)?$/u.test(env.REFSHELF_WAYLAND_HOST_DISPLAY||''),'Disposable Xvfb host display required for nested input');
    const auth=env.REFSHELF_WAYLAND_HOST_XAUTHORITY;
    assert.ok(auth && path.resolve(auth).startsWith(path.join(base,'tmp')+path.sep), 'Disposable Xvfb authority file required');
  }
  return base;
}
function assertWaylandTrace(trace) {
  assert.ok(/wl_display[@#]\d+\.get_registry\(/u.test(trace), 'No native Wayland registry evidence');
  const surfaces=[...trace.matchAll(/xdg_wm_base[@#]\d+\.get_xdg_surface\([^\r\n]*?\bwl_surface([@#]\d+)\)/gu)].map(match=>match[1]);
  assert.ok(surfaces.some(id=>trace.includes(`wl_surface${id}.commit(`)), 'No native Wayland xdg surface commit evidence');
}
function westonOutputId(log) {
  const matches=[...log.matchAll(/\bx11 output (\d+)x(\d+), window id ([1-9]\d*)\s*$/gmu)];
  assert.equal(matches.length,1,'Expected a unique private Weston X output ID');
  const [,width,height,id]=matches[0];
  assert.deepEqual([width,height],['1400','900'],'Unexpected Weston X output dimensions');
  return id;
}
function swayNativeView(tree,pid) {
  assert.ok(Number.isInteger(pid)&&pid>0);
  const views=[];
  function walk(node){
    if(node.pid===pid&&node.shell==='xdg_shell'&&node.window==null&&typeof node.app_id==='string'&&node.app_id&&Number.isInteger(node.id)&&node.id>0)views.push(node);
    for(const child of [...(node.nodes||[]),...(node.floating_nodes||[])])walk(child);
  }
  walk(tree);assert.equal(views.length,1,'Expected a unique native Sway view owned by app PID');
  return views[0];
}
function assertWaylandKeyTrace(trace) {
  const presses=new Set();
  for(const key of trace.matchAll(/wl_keyboard([@#]\d+)\.key\(\s*\d+,\s*\d+,\s*(\d+),\s*([01])\)/gu)){
    const id=key[1]+':'+key[2];
    if(key[3]==='1')presses.add(id);
    else if(presses.has(id))return;
  }
  assert.fail('No actual Wayland keyboard press and release evidence');
}
// Fail closed if a future CLI/clipboard regression reports a path outside the
// newly created synthetic fixture. Validate lexical scope before filesystem
// lookup, then refuse resolved aliases and non-regular files before any read.
function scopedRegularFile(base,candidate) {
  assert.ok(typeof candidate==='string' && path.isAbsolute(candidate) && path.normalize(candidate)===candidate && !candidate.includes('\0'), 'Expected an absolute normalized fixture path');
  const relative=path.relative(base,candidate);
  assert.ok(path.isAbsolute(base) && relative && relative!=='..' && !relative.startsWith('..'+path.sep) && !path.isAbsolute(relative), 'File escaped synthetic fixture scope');
  assert.ok(fs.realpathSync(base)===base && fs.realpathSync(candidate)===candidate, 'Resolved file escaped or aliased synthetic fixture scope');
  assert.ok(fs.lstatSync(candidate).isFile(), 'Expected a regular fixture file');
  return candidate;
}
function ownedMediaPath(library,relative) {
  assert.ok(typeof relative==='string' && relative.startsWith('media/') && relative.split('/').every(part=>part && part!=='.' && part!=='..' && !/[\\:\x00]/u.test(part)), 'Expected a safe relative owned media path');
  return scopedRegularFile(path.join(library,'media'),path.join(library,...relative.split('/')));
}
module.exports={fixturePng, parseLocalUriList, validateEnvironment, assertWaylandTrace, westonOutputId, swayNativeView, assertWaylandKeyTrace, scopedRegularFile, ownedMediaPath};
