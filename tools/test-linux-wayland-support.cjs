'use strict';
const assert = require('node:assert/strict');
const {test} = require('node:test');
const {inflateSync} = require('node:zlib');
const {pathToFileURL} = require('node:url');
const {fixturePng, parseLocalUriList, validateEnvironment, assertWaylandTrace} = require('./lib/wayland-smoke-support.cjs');

test('synthetic RGBA fixture decodes to the generated pixels', () => {
  const png = fixturePng(2, 1, [12, 34, 56, 255]);
  assert.equal(png.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
  assert.equal(png.readUInt32BE(16), 2);
  assert.equal(png.readUInt32BE(20), 1);
  const idatLength = png.readUInt32BE(33);
  assert.equal(png.toString('ascii', 37, 41), 'IDAT');
  assert.deepEqual(inflateSync(png.subarray(41, 41 + idatLength)), Buffer.from([0, 12, 34, 56, 255, 12, 34, 56, 255]));
});
test('URI list roundtrip distinguishes local Unicode paths and refuses remote hosts', () => {
  const path = '/tmp/Сова #%.png';
  assert.deepEqual(parseLocalUriList(`${pathToFileURL(path)}\r\n`), [path]);
  assert.throws(() => parseLocalUriList('file://remote/tmp/test.png'), /local/);
  assert.throws(() => parseLocalUriList('https://example.invalid/a.png'), /local/);
  assert.throws(() => parseLocalUriList('file:///tmp/%2e%2e/test.png'), /canonical/);
});
test('native evidence requires both registry and an xdg surface commit, not a launch flag', () => {
  assert.throws(() => assertWaylandTrace('ozone-platform=wayland'), /native Wayland/);
  assert.throws(() => assertWaylandTrace('wl_display@1.get_registry(new id wl_registry@2)'), /native Wayland/);
  assertWaylandTrace('wl_display@1.get_registry(new id wl_registry@2)\nxdg_wm_base@3.get_xdg_surface(new id xdg_surface@4, wl_surface@5)\nwl_surface@5.commit()');
});
test('refuses inherited X11, Wayland socket fd, and non-CI sessions', () => {
  const base = {CI:'true',GITHUB_ACTIONS:'true',REFSHELF_TEST_WAYLAND:'disposable-weston',REFSHELF_WAYLAND_MODE:'headless'};
  assert.throws(() => validateEnvironment({...base,CI:'false'}), /disposable/);
  assert.throws(() => validateEnvironment({...base,DISPLAY:':0'}), /native Wayland/);
  assert.throws(() => validateEnvironment({...base,WAYLAND_SOCKET:'3'}), /native Wayland/);
});

test('extracts only the unique private Weston X output ID from the recorded backend log',()=>{
  const sample='[13:14:49.438] x11 output 1400x900, window id 2097157\n[13:14:49.438] Output screen0 enabled';
  const {westonOutputId}=require('./lib/wayland-smoke-support.cjs');
  assert.equal(westonOutputId(sample),'2097157');
  assert.throws(()=>westonOutputId('x11 output 1400x900, window id 0'),/unique private Weston/u);
  assert.throws(()=>westonOutputId(sample+'\n[13:14:50.000] x11 output 1400x900, window id 2097158'),/unique private Weston/u);
  assert.throws(()=>westonOutputId(sample.replace('1400x900','800x600')),/dimensions/u);
});

test('matches exactly one native Sway window by owning process and rejects Xwayland',()=>{
  const {swayNativeView}=require('./lib/wayland-smoke-support.cjs');
  const view={id:42,pid:13,app_id:'refshelf',shell:'xdg_shell',window:null,focused:true};
  assert.deepEqual(swayNativeView({nodes:[{floating_nodes:[view]}]},13),view);
  assert.throws(()=>swayNativeView({nodes:[{...view,shell:'xwayland',window:20}]},13),/unique native Sway view/u);
  assert.throws(()=>swayNativeView({nodes:[view,{...view,id:43}]},13),/unique native Sway view/u);
  assert.throws(()=>swayNativeView({nodes:[view]},14),/unique native Sway view/u);
});
test('proof requires actual keyboard press and release on a Wayland receiver',()=>{
  const {assertWaylandKeyTrace}=require('./lib/wayland-smoke-support.cjs');
  assert.doesNotThrow(()=>assertWaylandKeyTrace('wl_keyboard#19.key(10, 20, 46, 1)\nwl_keyboard#19.key(11, 21, 46, 0)'));
  assert.throws(()=>assertWaylandKeyTrace('wl_keyboard#19.key(10, 20, 46, 1)\nwl_keyboard#19.key(11, 21, 47, 0)'),/keyboard press and release/u);
  assert.throws(()=>assertWaylandKeyTrace('no receiver key event'),/keyboard press and release/u);
});


test('scoped path guard refuses escaped or substituted fixture files before reading',t=>{
  const fs=require('node:fs'),os=require('node:os'),path=require('node:path');
  const {scopedRegularFile,ownedMediaPath}=require('./lib/wayland-smoke-support.cjs');
  const area=fs.mkdtempSync(path.join(fs.realpathSync(os.tmpdir()),'refshelf-scope-unit-'));
  t.after(()=>fs.rmSync(area,{recursive:true,force:true}));
  const library=path.join(area,'library'),media=path.join(library,'media');
  const source=path.join(media,'fixture #%.png'),outside=path.join(area,'excluded.png');
  fs.mkdirSync(media,{recursive:true});fs.writeFileSync(source,'fixture');fs.writeFileSync(outside,'excluded');
  assert.equal(ownedMediaPath(library,'media/fixture #%.png'),source);
  assert.equal(scopedRegularFile(media,source),source);
  assert.throws(()=>scopedRegularFile(media,outside),/scope/u);
  assert.throws(()=>scopedRegularFile(media,'fixture #%.png'),/absolute/u);
  assert.throws(()=>scopedRegularFile(media,media),/scope/u);
  assert.throws(()=>ownedMediaPath(library,'media/../excluded.png'),/owned media path/u);
  assert.throws(()=>ownedMediaPath(library,'../excluded.png'),/owned media path/u);
  assert.throws(()=>ownedMediaPath(library,outside),/owned media path/u);
  assert.throws(()=>ownedMediaPath(library,'catalog.sqlite'),/owned media path/u);
  if(process.platform==='linux'){
    const link=path.join(media,'linked.png');fs.symlinkSync(outside,link);
    assert.throws(()=>scopedRegularFile(media,link),/scope|regular/u);
    const redirected=path.join(media,'redirected');fs.symlinkSync(area,redirected,'dir');
    assert.throws(()=>scopedRegularFile(media,path.join(redirected,'excluded.png')),/scope/u);
  }
  assert.equal(fs.readFileSync(outside,'utf8'),'excluded');
});
