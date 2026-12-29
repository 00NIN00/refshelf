'use strict';
// Native Wayland exploratory test only. Run through run-linux-wayland-smoke.sh.
// This is not a fake DOM drag test and does not claim Niri/file-manager coverage.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const crypto = require('node:crypto');
const {execFileSync} = require('node:child_process');
const {pathToFileURL} = require('node:url');
const {fixturePng, parseLocalUriList, validateEnvironment, assertWaylandTrace, westonOutputId, swayNativeView, assertWaylandKeyTrace, scopedRegularFile, ownedMediaPath} = require('./lib/wayland-smoke-support.cjs');
const root = path.resolve(__dirname,'..');
const hash = data=>crypto.createHash('sha256').update(data).digest('hex');
function command(exe,args,options={}){
  return execFileSync(exe,args,{timeout:30000,killSignal:'SIGKILL',maxBuffer:16*1024*1024,...options});
}
function nativeKey(key,trace) {
  const offset=require('node:fs').statSync(trace).size;
  if(['sway','niri'].includes(process.env.REFSHELF_WAYLAND_MODE)){
    const args={'ctrl+c':['-M','ctrl','-k','c','-m','ctrl'],'ctrl+shift+c':['-M','ctrl','-M','shift','-k','c','-m','shift','-m','ctrl'],'ctrl+v':['-M','ctrl','-k','v','-m','ctrl']}[key];
    assert.ok(args,'Unexpected test shortcut');
    const sent=require('node:child_process').spawnSync('/usr/bin/wtype',['-s','100',...args,'-s','120'],{
      env:{...process.env,WAYLAND_DEBUG:'client'},encoding:'utf8',timeout:4000
    });
    assert.equal(sent.status,0,sent.error?.message||sent.stderr);
    assert.match(sent.stderr,/zwp_virtual_keyboard_v1[@#]\d+\.key\(/u,'No native virtual-keyboard sender proof');
    console.log('Native wtype sender emitted',key);
  } else {
    // xdotool talks ONLY to the outer Xvfb host; Weston delivers to native seat.
    const env={...process.env,DISPLAY:process.env.REFSHELF_WAYLAND_HOST_DISPLAY,XAUTHORITY:process.env.REFSHELF_WAYLAND_HOST_XAUTHORITY};
    delete env.WAYLAND_DISPLAY;
    command('/usr/bin/xdotool',['key','--clearmodifiers',key],{env});
  }
  return offset;
}
function swayMessage(...args){
  assert.equal(process.env.REFSHELF_WAYLAND_MODE,'sway');
  return JSON.parse(command('/usr/bin/swaymsg',['-s',process.env.SWAYSOCK,'-r',...args],{encoding:'utf8',timeout:3000}));
}
function hostFocus() {
  const env={...process.env,DISPLAY:process.env.REFSHELF_WAYLAND_HOST_DISPLAY,XAUTHORITY:process.env.REFSHELF_WAYLAND_HOST_XAUTHORITY};
  delete env.WAYLAND_DISPLAY;
  const xdo=(args)=>command('/usr/bin/xdotool',args,{env,encoding:'utf8',timeout:3000}).trim();
  // Xvfb has no window manager to assign X input focus automatically. Focus
  // only its unique Weston output, then click INSIDE that output so Weston
  // grants keyboard focus to a native Wayland client. No synthetic DOM input.
  // Weston 9 logs its own X output window ID, even when no WM_NAME is
  // exposed to xdotool on a bare Xvfb display. Use only that exact ID.
  const id=westonOutputId(require('node:fs').readFileSync(path.join(process.env.REFSHELF_WAYLAND_TMP,'weston.log'),'utf8'));
  const geometry=xdo(['getwindowgeometry','--shell',id]);
  assert.match(geometry,/^WIDTH=1400$/mu);assert.match(geometry,/^HEIGHT=900$/mu);
  xdo(['windowfocus','--sync',id]);
  assert.equal(xdo(['getwindowfocus','-f']),id,'Xvfb did not focus the Weston host');
  xdo(['mousemove','--window',id,'700','450','click','1']);
  return {id,geometry};
}
function externalCopy(mime,data) {
  // wl-copy is a separate real Wayland client. Redirect stdio so the serving
  // child cannot hold an inherited output pipe open after the parent returns.
  command('/usr/bin/wl-copy',['--type',mime],{input:data,stdio:['pipe','ignore','ignore']});
}
function externalRead(mime) {
  const types=command('/usr/bin/wl-paste',['--list-types'],{encoding:'utf8'}).trim().split(/\r?\n/u);
  assert.ok(types.includes(mime),`Wayland selection did not offer ${mime}; offered ${types.join(', ')}`);
  return command('/usr/bin/wl-paste',['--no-newline','--type',mime]);
}
async function decodedPixels(app,bytes) {
  const decoded=await app.evaluate(({nativeImage},encoded)=>{
    const image=nativeImage.createFromBuffer(Buffer.from(encoded,'base64'));
    if(image.isEmpty())return null;
    return {size:image.getSize(),bitmap:image.toBitmap().toString('hex')};
  },bytes.toString('base64'));
  assert.ok(decoded,'Electron failed to decode clipboard PNG');return decoded;
}
async function run(){
  const mode=process.env.REFSHELF_WAYLAND_MODE;
  const niri=mode==='niri'?require('./test-linux-niri-smoke.cjs').guard():null;
  if(niri)assert.equal(process.env.REFSHELF_NIRI_EXCHANGE,'clipboard');
  const run=niri?niri.run:validateEnvironment(); // Before loading Playwright or touching media.
  const {_electron}=require('playwright');
  const packageDir=await fs.realpath(process.argv[2]||'');
  const expectedPackageRoot=path.join(root,'.local/p11-linux');
  assert.ok(packageDir.startsWith(expectedPackageRoot+path.sep)&&/\/extracted\/RefShelf-[^/]+-linux-x64-preview$/u.test(packageDir),'Use the extracted package from this checkout');
  const build=JSON.parse(await fs.readFile(path.join(packageDir,'BUILD-INFO.json'),'utf8'));
  assert.equal(build.kind,'Linux x64 development preview');
  assert.equal(build.source_dirty,false);
  assert.equal(build.source_commit,command('git',['rev-parse','HEAD'],{cwd:root,encoding:'utf8'}).trim());
  assert.equal(build.release_version,require('../apps/desktop/package.json').version);
  const cli=path.join(packageDir,'resources/refshelf'),electron=path.join(packageDir,'RefShelf');
  const library=path.join(run,'library'),profile=path.join(run,'profile');
  const inputs=path.join(run,'fixtures');await fs.mkdir(inputs,{mode:0o700});
  const a=path.join(inputs,'Сова #%.png'),b=path.join(inputs,'Новая картинка #%.png'),c=path.join(inputs,'pixels.png');
  await fs.writeFile(a,fixturePng(16,12,[12,34,56,255]),{flag:'wx',mode:0o600});
  await fs.writeFile(b,fixturePng(11,7,[100,30,200,255]),{flag:'wx',mode:0o600});
  await fs.writeFile(c,fixturePng(5,9,[250,20,10,255]),{flag:'wx',mode:0o600});
  const fixtureHashes=new Map(await Promise.all([a,b,c].map(async p=>[p,hash(await fs.readFile(scopedRegularFile(inputs,p)))])));
  const parse=args=>JSON.parse(command(cli,[...args,'--json'],{encoding:'utf8'}));
  const nativePaste=async name=>{
    const staging=path.join(run,name);await fs.mkdir(staging,{mode:0o700});
    const r=JSON.parse(command(cli,['exchange-native','paste'],{input:JSON.stringify({directory:staging}),encoding:'utf8'}));
    assert.deepEqual(r.failed,[]);
    for(const pick of r.picks)if(pick.kind==='pixels')scopedRegularFile(staging,pick.path);
    return r.picks;
  };
  const info=parse(['library','init',library]);
  const imported=parse(['import',library,a]).added[0];assert.ok(imported.id);
  const original=ownedMediaPath(library,imported.own_path);
  assert.equal(hash(await fs.readFile(scopedRegularFile(path.join(library,'media'),original))),fixtureHashes.get(a));
  await fs.mkdir(profile,{mode:0o700});
  await fs.writeFile(path.join(profile,'last-library.json'),JSON.stringify({directory:library,id:info.library_id}),{mode:0o600,flag:'wx'});
  // Preserve stderr for Playwright's inspector handshake and capture a separate
  // libwayland trace from process start. Verify protocol traffic before running any
  // clipboard helpers (which are Wayland clients in their own right).
  const wrapper=path.join(run,'launch-electron.sh'),trace=path.join(run,'electron-wayland.log');
  await fs.writeFile(wrapper,'#!/bin/bash\nset -euo pipefail\nexec "$REFSHELF_TEST_ELECTRON" "$@" 2> >(tee -a "$REFSHELF_TEST_WAYLAND_TRACE" >&2)\n',{mode:0o700,flag:'wx'});
  const app=await _electron.launch({executablePath:wrapper,cwd:packageDir,
    env:{...process.env,REFSHELF_TEST_ELECTRON:electron,REFSHELF_TEST_WAYLAND_TRACE:trace,WAYLAND_DEBUG:'client'},
    args:['--user-data-dir='+profile,'--ozone-platform=wayland'],chromiumSandbox:true,timeout:30000});
  try {
    const page=await app.firstWindow();page.setDefaultTimeout(20000);
    const pageErrors=[];page.on('pageerror',e=>pageErrors.push(e.message));
    await page.waitForURL('refshelf://app/index.html');
    const tile=page.locator(`[data-item-id="${imported.id}"]`);
    await tile.waitFor({state:'visible'});
    await tile.locator('.thumb img').evaluate(img=>img.decode());
    const dims=await tile.locator('.thumb img').evaluate(img=>[img.naturalWidth,img.naturalHeight]);
    assert.ok(dims.every(n=>n>0&&n<=512));
    const search=page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам'});
    await search.fill('definitely-not-the-fixture');await tile.waitFor({state:'detached'});
    await search.fill('Сова');await tile.waitFor({state:'visible'});
    await search.fill('');await tile.waitFor({state:'visible'});
    assert.equal(await page.evaluate(()=>typeof window.require),'undefined');
    const native=await app.evaluate(({app,BrowserWindow})=>({isPackaged:app.isPackaged,version:app.getVersion(),ozone:app.commandLine.getSwitchValue('ozone-platform'),noSandbox:app.commandLine.hasSwitch('no-sandbox'),display:process.env.DISPLAY||null,sandbox:BrowserWindow.getAllWindows()[0].webContents.getLastWebPreferences().sandbox}));
    assert.equal(native.isPackaged,true);assert.equal(native.version,build.release_version);assert.equal(native.ozone,'wayland');
    assert.equal(native.noSandbox,false);assert.equal(native.display,null);assert.equal(native.sandbox,true);
    assertWaylandTrace(await fs.readFile(trace,'utf8'));
    console.log(`PASS ${mode}: packaged Electron gallery and xdg surface commit observed on private native Wayland socket, Chromium sandbox enabled.`);
    if(mode==='headless'){
      console.log('Headless mode intentionally makes no clipboard, input, drag or Niri claim.');
      assert.deepEqual(pageErrors,[]);return;
    }
    console.log('Probe native Wayland MIME in '+mode+' using separate wl-clipboard clients.');
    const checkFiles=async expected=>{
      const uris=parseLocalUriList(externalRead('text/uri-list').toString('utf8'));
      assert.deepEqual(uris,expected);
      for(const p of uris)scopedRegularFile(path.join(library,'media'),p);
    };
    const checkPixels=async bytes=>{
      const png=externalRead('image/png');assert.ok(png.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex')));
      assert.deepEqual(await decodedPixels(app,png),await decodedPixels(app,bytes));
    };
    const aBytes=await fs.readFile(scopedRegularFile(inputs,a)),cBytes=await fs.readFile(scopedRegularFile(inputs,c));
    // CLI -> external clients and external clients -> CLI.
    const copied=parse(['clipboard','copy',library,imported.id]);assert.deepEqual(copied.copied,[imported.id]);assert.deepEqual(copied.failed,[]);
    await checkFiles([original]);assert.equal(hash(await fs.readFile(scopedRegularFile(path.join(library,'media'),original))),fixtureHashes.get(a));
    console.log('PASS CLI to native wl-paste: exact file URI and original bytes verified.');
    externalCopy('text/uri-list',Buffer.from(`${pathToFileURL(b)}\r\n`));
    assert.deepEqual(await nativePaste('paste-uri'),[{path:b,kind:'file'}]);
    console.log('PASS native wl-copy to CLI: exact Unicode file URI verified.');
    const copiedPixels=parse(['clipboard','copy',library,'--active-pixels',imported.id]);assert.deepEqual(copiedPixels.copied,[imported.id]);
    await checkPixels(aBytes);
    console.log('PASS CLI to native wl-paste: PNG MIME and decoded pixels verified.');
    externalCopy('image/png',cBytes);
    const pastedPixels=await nativePaste('paste-png');assert.equal(pastedPixels.length,1);assert.equal(pastedPixels[0].kind,'pixels');
    assert.equal(hash(await fs.readFile(scopedRegularFile(path.join(run,'paste-png'),pastedPixels[0].path))),fixtureHashes.get(c));
    console.log('PASS native wl-copy to CLI: PNG bytes and hash verified.');
    if(mode==='nested-cli'){
      assert.equal(parse(['library','check',library]).integrity,'ok');
      assert.deepEqual(pageErrors,[]);
      console.log('PASS named Weston nested CLI-only scope (no GUI keys or drag claim).');
      return;
    }
    // Optional real GUI toolkit client (independent of wl-clipboard readers).
    if(mode==='nested-gtk'){
      parse(['clipboard','copy',library,imported.id]);
      const gr=JSON.parse(command('/usr/bin/python3',[path.join(root,'tools/linux-wayland-gtk-fixture.py'),'files'],{encoding:'utf8',env:{...process.env,GDK_BACKEND:'wayland'}}));
      assert.equal(gr.backend,'GdkWaylandDisplay');assert.deepEqual(parseLocalUriList(gr.uris.join('\n')),[original]);
      parse(['clipboard','copy',library,'--active-pixels',imported.id]);
      const gp=JSON.parse(command('/usr/bin/python3',[path.join(root,'tools/linux-wayland-gtk-fixture.py'),'pixels'],{encoding:'utf8',env:{...process.env,GDK_BACKEND:'wayland'}}));
      assert.equal(gp.backend,'GdkWaylandDisplay');
      assert.deepEqual(await decodedPixels(app,Buffer.from(gp.png,'base64')),await decodedPixels(app,aBytes));
      console.log('PASS nested-gtk: separate native GTK client received URI and PNG pixels.');
    }
    // GUI shortcut -> actual IPC -> native MIME. Unlike CDP keyboard emulation,
    // xdotool drives the private X11 host input seat; Weston delivers to the app.
    const focusApp=async()=>{
      if(niri){
        const view=()=>{const v=niri.msg('windows').filter(w=>w.app_id==='refshelf');assert.equal(v.length,1);assert.ok(Number.isInteger(v[0].id)&&v[0].id>0);return v[0];};
        const candidate=view();
        niri.action('focus-window','--id',String(candidate.id));
        const deadline=Date.now()+8000;
        let last;
        do{
          last={niri:view().is_focused,native:await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].isFocused()),renderer:await page.evaluate(()=>document.hasFocus())};
          if(last.niri&&last.native&&last.renderer){
            await tile.click(); // select real card; shortcut remains native wtype.
            last={niri:view().is_focused,native:await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].isFocused()),renderer:await page.evaluate(()=>document.hasFocus())};
            if(last.niri&&last.native&&last.renderer){console.log('Confirmed actual native Niri IPC focus:',JSON.stringify({id:candidate.id,last}));return;}
          }
          await new Promise(resolve=>setTimeout(resolve,100));
        }while(Date.now()<deadline);
        assert.fail('Niri did not grant actual native focus: '+JSON.stringify(last));
      }
      if(mode==='sway'){
        const pid=await app.evaluate(()=>process.pid);
        const view=()=>swayNativeView(swayMessage('-t','get_tree'),pid);
        const candidate=view();
        const reply=swayMessage('[con_id='+candidate.id+'] focus');
        assert.ok(reply.length===1&&reply[0].success===true,'Sway explicitly rejected native view focus');
        const deadline=Date.now()+8000;
        let last;
        do{
          last={sway:view().focused,native:await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].isFocused()),renderer:await page.evaluate(()=>document.hasFocus())};
          if(last.sway&&last.native&&last.renderer){
            await tile.click(); // select real card; shortcut event is native wtype.
            last={sway:view().focused,native:await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].isFocused()),renderer:await page.evaluate(()=>document.hasFocus())};
            if(last.sway&&last.native&&last.renderer){
              console.log('Confirmed actual Sway native xdg_shell focus:',JSON.stringify({id:candidate.id,pid,app_id:candidate.app_id,last}));
              return;
            }
          }
          await new Promise(resolve=>setTimeout(resolve,100));
        }while(Date.now()<deadline);
        assert.fail('Sway did not grant native focus: '+JSON.stringify({id:candidate.id,pid,last}));
      }
      await app.evaluate(({BrowserWindow})=>{const win=BrowserWindow.getAllWindows()[0];win.maximize();win.focus();});
      // Weston configures/resizes the native window asynchronously. Wait for
      // its actual maximized client viewport before clicking the output.
      await page.waitForFunction(()=>innerWidth>=1300&&innerHeight>=800,undefined,{timeout:10000});
      const focusState=async()=>({
        native:await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows()[0].isFocused()),
        renderer:await page.evaluate(()=>document.hasFocus())
      });
      const deadline=Date.now()+8000;
      let host,last;
      do {
        host=hostFocus();
        const clickDeadline=Math.min(deadline,Date.now()+800);
        do {
          last=await focusState();
          if(last.native&&last.renderer) {
            await tile.click(); // select real card; native shortcuts remain external.
            last=await focusState();
            if(last.native&&last.renderer){
              console.log('Confirmed compositor focus through private Xvfb host:',JSON.stringify(host));
              return;
            }
          }
          await new Promise(resolve=>setTimeout(resolve,100));
        } while(Date.now()<clickDeadline);
      } while(Date.now()<deadline);
      assert.fail('Compositor did not focus the native Electron window: '+JSON.stringify({host,last}));
    };
    const verifyKey=async offset=>{
      const deadline=Date.now()+2000;let failure;
      do{
        try{assertWaylandKeyTrace((await fs.readFile(trace)).subarray(offset).toString('utf8'));console.log('PASS actual Wayland keyboard receiver press/release');return;}
        catch(error){failure=error;}
        await new Promise(resolve=>setTimeout(resolve,100));
      }while(Date.now()<deadline);
      throw failure;
    };
    const toast=message=>page.locator('.toast').filter({hasText:message}).waitFor({state:'visible'});
    await focusApp();const filesKey=nativeKey('ctrl+c',trace);await toast('Файлов в буфере: 1');await checkFiles([original]);await verifyKey(filesKey);
    await focusApp();const pixelsKey=nativeKey('ctrl+shift+c',trace);await toast('Скопировано в буфер обмена');await checkPixels(aBytes);await verifyKey(pixelsKey);
    await focusApp();
    const initialIds=await page.locator('[data-item-id]').evaluateAll(nodes=>nodes.map(n=>n.dataset.itemId));
    async function pasteViaGui(mime,bytes,expectedName,expectedHash){
      externalCopy(mime,bytes);await focusApp();const pasteKey=nativeKey('ctrl+v',trace);
      const dlg=page.locator('dialog[open]');await dlg.getByRole('heading',{name:'Импорт медиа'}).waitFor();
      await verifyKey(pasteKey);
      await dlg.locator('.import-file-name').filter({hasText:expectedName}).waitFor();
      const pixelWarning='Clipboard provided image pixels only, not the original file.';
      const notes=dlg.locator('.rs-exchange-notes p');
      if(mime==='image/png'){
        await notes.first().waitFor();
        assert.deepEqual(await notes.allTextContents(),[pixelWarning]);
      }
      const before=await page.locator('[data-item-id]').count();
      await dlg.getByRole('button',{name:'Добавить',exact:true}).click();
      if(mime==='image/png'){
        // Unlike URI import, pixel-only paste intentionally retains the
        // import report so the user sees the source-format warning. Require
        // exact successful counters, no failed rows, and acknowledge it.
        const report=dlg.locator('.rs-import-summary');
        await report.waitFor({state:'visible',timeout:30000});
        assert.equal((await report.textContent()).trim(),'\u0414\u043e\u0431\u0430\u0432\u043b\u0435\u043d\u043e: 1 \u00b7 \u041f\u0435\u0440\u0435\u043d\u0435\u0441\u0435\u043d\u043e \u0438\u0437 \u0432\u043d\u0435\u0448\u043d\u0438\u0445: 0 \u00b7 \u0414\u0443\u0431\u043b\u0438: 0 \u00b7 \u041e\u0448\u0438\u0431\u043a\u0438: 0');
        assert.equal(await dlg.locator('.rs-warning').count(),0);
        assert.deepEqual(await notes.allTextContents(),[pixelWarning]);
        await dlg.locator('.dialog-actions').getByRole('button',{name:'\u0417\u0430\u043a\u0440\u044b\u0442\u044c',exact:true}).click();
        console.log('PASS GUI PNG clipboard: import report confirmed one added, zero duplicate/failed, expected pixel-only warning acknowledged.');
      }
      await dlg.waitFor({state:'hidden',timeout:30000});
      await page.waitForFunction(count=>document.querySelectorAll('[data-item-id]').length===count+1,before);
      const nextIds=await page.locator('[data-item-id]').evaluateAll(nodes=>nodes.map(n=>n.dataset.itemId));
      const newId=nextIds.find(id=>!initialIds.includes(id));assert.ok(newId);initialIds.push(newId);
      const details=parse(['item','info',library,newId]);
      assert.ok(details.own_path,'Imported GUI pick has no owned path');
      assert.equal(hash(await fs.readFile(ownedMediaPath(library,details.own_path))),expectedHash);
      console.log('PASS GUI native clipboard import:',mime,'owned SHA-256 matches source fixture.');
    }
    await pasteViaGui('text/uri-list',Buffer.from(`${pathToFileURL(b)}\r\n`),path.basename(b),fixtureHashes.get(b));
    await pasteViaGui('image/png',cBytes,'clipboard.png',fixtureHashes.get(c));
    for(const [name,before] of fixtureHashes)assert.equal(hash(await fs.readFile(scopedRegularFile(inputs,name))),before);
    assert.equal(hash(await fs.readFile(scopedRegularFile(path.join(library,'media'),original))),fixtureHashes.get(a));
    assert.equal(parse(['library','check',library]).integrity,'ok');
    assert.deepEqual(pageErrors,[]);
    console.log('PASS '+mode+': actual native Wayland file URI and PNG clipboard round-trips via CLI and app shortcuts, imported bytes and originals verified. No file-manager drag/drop, GPU or full-desktop acceptance claim.');
  } finally {await app.close();}
}
run().catch(error=>{console.error(error);console.error('Exploratory test did not pass; native desktop acceptance remains unverified.');process.exitCode=1;});
