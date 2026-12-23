'use strict';
// A separate real native DnD probe. No CDP drag, no DataTransfer construction.
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const sync=require('node:fs');
const path=require('node:path');
const crypto=require('node:crypto');
const {spawn,execFileSync}=require('node:child_process');
const {fixturePng,validateEnvironment,swayNativeView,assertWaylandTrace,parseLocalUriList,scopedRegularFile,ownedMediaPath}=require('./lib/wayland-smoke-support.cjs');
const root=path.resolve(__dirname,'..');
const sha=bytes=>crypto.createHash('sha256').update(bytes).digest('hex');
const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms));
function command(exe,args,opts={}){
  return execFileSync(exe,args,{encoding:'utf8',timeout:15000,maxBuffer:8*1024*1024,...opts});
}
async function until(get,label,timeout=10000){
  const deadline=Date.now()+timeout;let failure;
  do {try{const result=await get();if(result)return result;}catch(e){failure=e;}
    await wait(100);
  }while(Date.now()<deadline);
  throw Error(label+(failure?': '+failure.message:''));
}
function linesChild(exe,args,log,env){
  const fd=sync.openSync(log,'wx',0o600);
  let child;
  try{child=spawn(exe,args,{env,stdio:['pipe','pipe',fd]});}finally{sync.closeSync(fd);}
  const lines=[];let pending='',error;
  child.on('error',e=>{error=e});
  child.stdin.on('error',e=>{error=e});
  child.stdout.setEncoding('utf8');
  child.stdout.on('data',chunk=>{
    pending+=chunk;
    for(;;){
      const index=pending.indexOf('\n');if(index<0)break;
      lines.push(pending.slice(0,index).trim());pending=pending.slice(index+1);
      if(lines.length>10000){error=Error('Fixture output limit exceeded');child.kill();break;}
    }
  });
  const healthy=()=>{if(error)throw error;if(child.exitCode!==null)throw Error(exe+' exited '+child.exitCode);};
  return {child,lines,healthy,async stop(){
    if(child.exitCode!==null)return;
    const exited=new Promise(resolve=>child.once('exit',resolve));child.kill();
    await Promise.race([exited,wait(2000)]);
    if(child.exitCode===null)child.kill('SIGKILL');
  }};
}
function sway(...args){
  assert.equal(process.env.REFSHELF_TEST_DND,'disposable-sway-pointer');
  return JSON.parse(command('/usr/bin/swaymsg',['-s',process.env.SWAYSOCK,'-r',...args],{timeout:4000}));
}
function view(pid){return swayNativeView(sway('-t','get_tree'),pid);}
function swayWindowCommand(id,cmd){
  assert.ok(Number.isInteger(id)&&id>0);
  const response=sway('[con_id='+id+'] '+cmd);
  assert.ok(Array.isArray(response)&&response.length>0&&response.every(x=>x.success===true),'Sway rejected '+cmd+': '+JSON.stringify(response));
}
function niriView(niri,appId){
  const views=niri.msg('windows').filter(w=>w.app_id===appId);
  assert.equal(views.length,1,'Expected one native Niri view for '+appId);
  const v=views[0];assert.ok(Number.isInteger(v.id)&&v.id>0);
  return v;
}
function niriRect(niri,v){
  assert.equal(v.is_floating,true);
  const workspaces=niri.msg('workspaces');
  assert.ok(workspaces.some(w=>w.id===v.workspace_id&&w.is_active===true&&w.output==='winit'),'Niri view not on active output workspace');
  const g=v.layout,origin=g.tile_pos_in_workspace_view;
  assert.ok(origin&&g.window_offset_in_tile&&g.window_size);
  return {x:origin[0]+g.window_offset_in_tile[0],y:origin[1]+g.window_offset_in_tile[1],width:g.window_size[0],height:g.window_size[1]};
}
function contentRect(v,niri){
  if(niri){
    const r=niriRect(niri,v);assert.ok(Object.values(r).every(Number.isInteger)&&r.x>=0&&r.y>=0&&r.width>0&&r.height>0&&r.x+r.width<=1280&&r.y+r.height<=800,'Niri view not wholly inside disposable output: '+JSON.stringify(r));return r;
  }
  const a=v.rect,b=v.window_rect;
  const r={x:a.x+b.x,y:a.y+b.y,width:b.width,height:b.height};
  assert.ok(Object.values(r).every(Number.isInteger)&&r.x>=0&&r.y>=0&&r.width>0&&r.height>0&&r.x+r.width<=1400&&r.y+r.height<=900,'View not wholly inside disposable output: '+JSON.stringify(r));
  return r;
}
function center(global,local){
  assert.ok(local&&local.x>=0&&local.y>=0&&local.width>0&&local.height>0&&local.x+local.width<=global.width&&local.y+local.height<=global.height,'Invalid local target geometry');
  return {x:Math.floor(global.x+local.x+local.width/2),y:Math.floor(global.y+local.y+local.height/2)};
}
function nonoverlap(a,b){return a.x+a.width<=b.x||b.x+b.width<=a.x||a.y+a.height<=b.y||b.y+b.height<=a.y;}
async function main(){
  const niri=process.env.REFSHELF_WAYLAND_MODE==='niri'?require('./test-linux-niri-smoke.cjs').guard():null;
  const run=niri?niri.run:validateEnvironment();
  if(niri){
    assert.equal(process.env.REFSHELF_NIRI_EXCHANGE,'dnd');
    const o=niri.outputs.winit;assert.ok(o&&o.logical);
    assert.deepEqual([o.logical.x,o.logical.y,o.logical.width,o.logical.height,o.logical.scale],[0,0,1280,800,1]);
  }else{
    assert.equal(process.env.REFSHELF_WAYLAND_MODE,'sway');assert.equal(process.env.REFSHELF_TEST_DND,'disposable-sway-pointer');
  }
  const packageDir=await fs.realpath(process.argv[2]||'');
  assert.ok(packageDir.startsWith(path.join(root,'.local/p11-linux')+path.sep)&&/\/extracted\/RefShelf-[^/]+-linux-x64-preview$/u.test(packageDir));
  const build=JSON.parse(await fs.readFile(path.join(packageDir,'BUILD-INFO.json'),'utf8'));
  assert.equal(build.kind,'Linux x64 development preview');assert.equal(build.source_dirty,false);
  assert.equal(build.source_commit,command('git',['rev-parse','HEAD'],{cwd:root}).trim());
  assert.equal(build.release_version,require('../apps/desktop/package.json').version);
  const cli=path.join(packageDir,'resources/refshelf'),electron=path.join(packageDir,'RefShelf');
  const parse=args=>JSON.parse(command(cli,[...args,'--json']));
  const fixtures=path.join(run,'fixtures'),library=path.join(run,'library'),profile=path.join(run,'profile');
  await fs.mkdir(fixtures,{mode:0o700});await fs.mkdir(profile,{mode:0o700});
  const a=path.join(fixtures,'outbound synthetic #%.png'),b=path.join(fixtures,'inbound synthetic #%.png');
  const aBytes=fixturePng(16,12,[12,34,56,255]),bBytes=fixturePng(9,11,[90,20,180,255]);
  await fs.writeFile(a,aBytes,{flag:'wx',mode:0o600});await fs.writeFile(b,bBytes,{flag:'wx',mode:0o600});
  const info=parse(['library','init',library]);const originalItem=parse(['import',library,a]).added[0];
  const original=ownedMediaPath(library,originalItem.own_path);assert.equal(sha(await fs.readFile(scopedRegularFile(path.join(library,'media'),original))),sha(aBytes));
  await fs.writeFile(path.join(profile,'last-library.json'),JSON.stringify({directory:library,id:info.library_id}),{mode:0o600,flag:'wx'});
  const trace=path.join(run,'electron-wayland.log'),wrapper=path.join(run,'launch-electron.sh');
  await fs.writeFile(wrapper,'#!/bin/bash\nset -euo pipefail\nexec "$REFSHELF_TEST_ELECTRON" "$@" 2> >(tee -a "$REFSHELF_TEST_WAYLAND_TRACE" >&2)\n',{mode:0o700,flag:'wx'});
  const pointer=linesChild(path.join(run,'pointer-fixture'),[],path.join(run,'pointer.log'),{...process.env,WAYLAND_DEBUG:'client'});
  let gtk,app;
  try {
    await until(()=>{pointer.healthy();return pointer.lines.includes('READY');},'Native virtual pointer did not connect');
    if(!niri)await until(()=>sway('-t','get_inputs').some(x=>x.type==='pointer'),'Compositor did not register a native virtual pointer');
    const send=async line=>{
      pointer.healthy();const seen=pointer.lines.filter(x=>x==='OK').length;
      pointer.child.stdin.write(line+'\n');
      await until(()=>{pointer.healthy();return pointer.lines.filter(x=>x==='OK').length>seen;},'Pointer did not acknowledge '+line,4000);
    };
    const move=point=>send('move '+point.x+' '+point.y);
    const drag=async(from,to)=>{
      await move(from);await wait(400);await send('down');await wait(100);
      try{
        for(let i=1;i<=24;i++){
          await move({x:Math.round(from.x+(to.x-from.x)*i/24),y:Math.round(from.y+(to.y-from.y)*i/24)});
          await wait(35);
        }
        await wait(250);
      }finally{await send('up');}
    };
    app=await require('playwright')._electron.launch({executablePath:wrapper,cwd:packageDir,
      env:{...process.env,REFSHELF_TEST_ELECTRON:electron,REFSHELF_TEST_WAYLAND_TRACE:trace,WAYLAND_DEBUG:'client'},
      args:['--user-data-dir='+profile,'--ozone-platform=wayland'],chromiumSandbox:true,timeout:30000});
    const page=await app.firstWindow();page.setDefaultTimeout(20000);
    const pageErrors=[];page.on('pageerror',err=>pageErrors.push(err.message));
    await page.waitForURL('refshelf://app/index.html');
    const tile=page.locator('[data-item-id="'+originalItem.id+'"]');await tile.waitFor({state:'visible'});
    await tile.locator('.thumb img').evaluate(img=>img.decode());
    const native=await app.evaluate(({app,BrowserWindow})=>({pid:process.pid,packed:app.isPackaged,ozone:app.commandLine.getSwitchValue('ozone-platform'),noSandbox:app.commandLine.hasSwitch('no-sandbox'),display:process.env.DISPLAY||null,sandbox:BrowserWindow.getAllWindows()[0].webContents.getLastWebPreferences().sandbox}));
    assert.deepEqual({packed:native.packed,ozone:native.ozone,noSandbox:native.noSandbox,display:native.display,sandbox:native.sandbox},{packed:true,ozone:'wayland',noSandbox:false,display:null,sandbox:true});
    assertWaylandTrace(await fs.readFile(trace,'utf8'));
    gtk=linesChild('/usr/bin/python3',[path.join(root,'tools/linux-wayland-dnd-gtk.py'),b],path.join(run,'gtk-dnd.log'),{...process.env,GDK_BACKEND:'wayland',WAYLAND_DEBUG:'client'});
    const gtkEvents=()=>gtk.lines.map(line=>JSON.parse(line));
    const appNativeView=()=>niri?niriView(niri,'refshelf'):view(native.pid);
    const gtkNativeView=()=>niri?niriView(niri,'refshelf-dnd-gtk'):view(gtk.child.pid);
    const appView=await until(()=>appNativeView(),'Native Electron view absent');
    const gtkView=await until(()=>{gtk.healthy();return gtkNativeView();},'Native GTK view absent');
    assert.notEqual(appView.id,gtkView.id);
    // Two exact independent compositor-managed windows, never use guessed
    // desktop coordinates or fake drag events.
    if(niri){
      const aid=String(appView.id),gid=String(gtkView.id);
      niri.action('move-window-to-floating','--id',aid);
      niri.action('set-window-width','--id',aid,'880');
      niri.action('set-window-height','--id',aid,'720');
      niri.action('move-floating-window','--id',aid,'-x','10','-y','20');
      if(!gtkView.is_floating)niri.action('move-window-to-floating','--id',gid);
      niri.action('move-floating-window','--id',gid,'-x','930','-y','20');
      niri.action('focus-window','--id',aid);
    }else{
      swayWindowCommand(appView.id,'floating enable, border none, resize set width 980 px height 820 px, move position 15 px 20 px');
      // GTK is fixed-size and floated by its initial map rule, never tiled first.
      swayWindowCommand(gtkView.id,'move position 1020 px 20 px');
      swayWindowCommand(appView.id,'focus');
    }
    let measured;
    let layout;
    try{
      layout=await until(async()=>{
        gtk.healthy();
        const av=appNativeView(),gv=gtkNativeView(),ar=contentRect(av,niri),gr=contentRect(gv,niri);
        const event=gtkEvents().filter(x=>x.event==='layout').at(-1);
        const viewport=await page.evaluate(()=>({width:innerWidth,height:innerHeight}));
        // Wayland prohibits window-global coordinates. Electron dimensions
        // still describe its actual content and outer bounds; Niri supplies
        // global window geometry, and the pointer later proves the origin.
        const bounds=niri?await app.evaluate(({BrowserWindow})=>{
          const win=BrowserWindow.getAllWindows()[0];
          return {outer:win.getBounds(),content:win.getContentBounds()};
        }):null;
        measured={ar,gr,event,viewport,bounds};
        const exactGeometry=niri?
          bounds.outer.width===ar.width&&bounds.outer.height===ar.height&&
          bounds.content.width===viewport.width&&bounds.content.height===viewport.height&&
          viewport.width<=ar.width&&viewport.height<=ar.height:
          viewport.width===ar.width&&viewport.height===ar.height;
        if(!event||event.backend!=='GdkWaylandDisplay'||event.pid!==gtk.child.pid||event.width!==gr.width||event.height!==gr.height||
          !exactGeometry||!nonoverlap(ar,gr))return null;
        return {ar,gr,gtk:event,viewport,bounds};
      },'Independent window layouts did not settle with matching IPC/client geometry',12000);
    }catch(error){console.error('Last measured native geometry:',JSON.stringify(measured));throw error;}
    console.log('Verified native non-overlapping view geometry:',JSON.stringify(layout));
    await page.evaluate(()=>{
      window.__waylandDndEvents=[];
      document.addEventListener('pointermove',e=>window.__waylandLastPointer={seq:(window.__waylandLastPointer?.seq||0)+1,trusted:e.isTrusted,x:e.clientX,y:e.clientY},true);
      document.addEventListener('dragstart',e=>window.__waylandDndEvents.push({kind:'dragstart',trusted:e.isTrusted,card:!!e.target.closest?.('[data-rs-export-card]')}),true);
      document.addEventListener('drop',e=>window.__waylandDndEvents.push({kind:'drop',trusted:e.isTrusted,files:e.dataTransfer?.files?.length??0}),true);
    });
    if(niri){
      // A framed Wayland surface has non-client title/shadow pixels. Use two
      // measured actual pointer events inside its outer rectangle to obtain
      // the renderer content origin, rather than assuming decorations.
      // No buttons (and no drag) are sent during calibration.
      const outer=layout.ar;
      async function sample(dx,dy){
        const point={x:Math.floor(outer.x+outer.width/2)+dx,y:Math.floor(outer.y+outer.height/2)+dy};
        const previous=await page.evaluate(()=>window.__waylandLastPointer?.seq||0);
        await move(point);
        const p=await until(async()=>{
          const p=await page.evaluate(()=>window.__waylandLastPointer);
          return p?.trusted&&p.seq>previous?p:null;
        },'Actual Niri pointer calibration did not reach renderer',5000);
        return {x:point.x-p.x,y:point.y-p.y};
      }
      const a=await sample(-40,-20),b=await sample(40,20);
      assert.deepEqual(a,b,'Two genuine native pointer events did not yield one stable content origin');
      const ar={...a,...layout.viewport};
      assert.ok(Object.values(ar).every(Number.isInteger)&&ar.x>=outer.x&&ar.y>=outer.y&&
        ar.x+ar.width<=outer.x+outer.width&&ar.y+ar.height<=outer.y+outer.height,
        'Measured content rectangle escaped the native window');
      assert.ok(nonoverlap(ar,layout.gr));
      layout={...layout,outer,ar};
      console.log('Verified native pointer content origin from two actual renderer events:',JSON.stringify({outer,content:ar}));
    }
    const fromCard=center(layout.ar,await tile.boundingBox());
    // Native select and prepare the card, wait for the already existing
    // ticket-preparation path, then drag using the retained real pointer.
    await move(fromCard);
    if(niri){
      // Check the actual Wayland pointer reached the intended local point;
      // Winit output may report a flip, never guess from host X coordinates.
      await until(async()=>{
        const p=await page.evaluate(()=>window.__waylandLastPointer);
        return p?.trusted&&Math.abs(p.x-(fromCard.x-layout.ar.x))<=2&&Math.abs(p.y-(fromCard.y-layout.ar.y))<=2;
      },'Native Niri pointer did not land on measured card coordinates',5000);
    }
    await send('down');await send('up');await wait(700);
    const sink=center(layout.gr,layout.gtk.sink);
    await drag(fromCard,sink);
    const out=await until(()=>{gtk.healthy();return gtkEvents().find(x=>x.event==='sink-data');},'GTK did not receive outgoing file URI',12000);
    assert.equal(out.success,true);assert.equal(out.action,2);
    assert.deepEqual(parseLocalUriList(out.uris.join('\n')),[original]);
    assert.equal(sha(await fs.readFile(scopedRegularFile(path.join(library,'media'),original))),sha(aBytes));
    assert.ok((await page.evaluate(()=>window.__waylandDndEvents)).some(x=>x.kind==='dragstart'&&x.trusted&&x.card),'No actual trusted Electron card dragstart');
    assert.match(await fs.readFile(trace,'utf8'),/wl_data_device[@#]\d+\.start_drag\(/u,'No native Wayland outgoing drag protocol');
    console.log('PASS native RefShelf -> GTK: actual pointer gesture, trusted dragstart, Wayland start_drag, exact URI and original SHA-256.');
    const beforeTrace=(await fs.stat(trace)).size;
    const fromGtk=center(layout.gr,layout.gtk.source);
    const intoGallery=center(layout.ar,await page.locator('.gallery-scroll').boundingBox());
    await drag(fromGtk,intoGallery);
    await until(()=>gtkEvents().some(x=>x.event==='source-data'),'GTK did not serve its URI during incoming drag');
    const inEvents=await page.evaluate(()=>window.__waylandDndEvents);
    assert.ok(inEvents.some(x=>x.kind==='drop'&&x.trusted&&x.files===1),'No native trusted file drop received by RefShelf');
    const inTrace=(await fs.readFile(trace)).subarray(beforeTrace).toString('utf8');
    assert.match(inTrace,/wl_data_device[@#]\d+\.enter\(/u,'No native Wayland incoming drag enter');
    assert.match(inTrace,/wl_data_device[@#]\d+\.drop\(/u,'No native Wayland incoming drop');
    const dlg=page.locator('dialog[open]');
    await dlg.locator('.import-file-name').filter({hasText:path.basename(b)}).waitFor();
    await dlg.getByRole('button',{name:'\u0414\u043e\u0431\u0430\u0432\u0438\u0442\u044c',exact:true}).click();
    await dlg.waitFor({state:'hidden',timeout:30000});
    await page.waitForFunction(()=>document.querySelectorAll('[data-item-id]').length===2);
    const ids=await page.locator('[data-item-id]').evaluateAll(nodes=>nodes.map(n=>n.dataset.itemId));
    const added=ids.find(id=>id!==originalItem.id);assert.ok(added);
    const detail=parse(['item','info',library,added]);assert.ok(detail.own_path);
    assert.equal(sha(await fs.readFile(ownedMediaPath(library,detail.own_path))),sha(bBytes));
    assert.equal(sha(await fs.readFile(scopedRegularFile(fixtures,b))),sha(bBytes));assert.equal(sha(await fs.readFile(scopedRegularFile(fixtures,a))),sha(aBytes));
    assert.equal(sha(await fs.readFile(scopedRegularFile(path.join(library,'media'),original))),sha(aBytes));assert.equal(parse(['library','check',library]).integrity,'ok');
    assert.deepEqual(pageErrors,[]);
    const pointerTrace=await fs.readFile(path.join(run,'pointer.log'),'utf8');
    assert.match(pointerTrace,/zwlr_virtual_pointer_v1[@#]\d+\.motion_absolute\(/u);
    assert.match(pointerTrace,/zwlr_virtual_pointer_v1[@#]\d+\.button\(/u);
    console.log('PASS native GTK -> RefShelf: genuine pointer, trusted drop, Wayland enter/drop, exact owned SHA-256, unchanged originals; library integrity ok.');
  }finally {
    if(pointer.child.exitCode===null)pointer.child.stdin.end('quit\n');
    if(gtk)await gtk.stop();
    if(app)await app.close();
    await pointer.stop();
  }
}
main().catch(e=>{console.error(e);console.error('Native drag probe failed; no both-direction acceptance.');process.exitCode=1;});
