'use strict';
// A separate nested Niri smoke, no claim of real TTY, file manager or GPU.
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const sync=require('node:fs');
const path=require('node:path');
const crypto=require('node:crypto');
const {execFileSync}=require('node:child_process');
const {fixturePng,assertWaylandTrace}=require('./lib/wayland-smoke-support.cjs');
const root=path.resolve(__dirname,'..');
const sha=bytes=>crypto.createHash('sha256').update(bytes).digest('hex');
const cmd=(exe,args,opts={})=>execFileSync(exe,args,{encoding:'utf8',timeout:15000,maxBuffer:8*1024*1024,...opts});
function guard(){
  const env=process.env,uid=process.getuid();
  assert.ok(process.platform==='linux'&&uid!==0&&env.CI==='true'&&env.GITHUB_ACTIONS==='true'&&env.REFSHELF_TEST_NIRI==='disposable-niri');
  assert.ok(!env.DISPLAY&&!env.WAYLAND_SOCKET&&env.XDG_SESSION_TYPE==='wayland'&&env.XDG_CURRENT_DESKTOP==='niri');
  assert.ok(env.DBUS_SESSION_BUS_ADDRESS&&!env.DBUS_SESSION_BUS_ADDRESS.includes('autolaunch'));
  const run=env.REFSHELF_NIRI_TMP;
  assert.ok(/^refshelf-niri\.[A-Za-z0-9]{8}$/u.test(path.relative(env.RUNNER_TEMP,run))&&sync.realpathSync(run)===run);
  for(const [key,name] of Object.entries({XDG_RUNTIME_DIR:'runtime',HOME:'home',XDG_CONFIG_HOME:'config',XDG_DATA_HOME:'data',XDG_CACHE_HOME:'cache',TMPDIR:'tmp'})){
    assert.equal(env[key],path.join(run,name));
  }
  for(const dir of [run,...['runtime','home','config','data','cache','tmp'].map(x=>path.join(run,x))]){
    const s=sync.lstatSync(dir);assert.ok(s.isDirectory()&&s.uid===uid&&(s.mode&0o777)===0o700);
  }
  assert.match(env.WAYLAND_DISPLAY,/^wayland-\d+$/u);
  assert.equal(path.dirname(env.NIRI_SOCKET),env.XDG_RUNTIME_DIR);
  assert.match(path.basename(env.NIRI_SOCKET),/^niri\.wayland-\d+\.\d+\.sock$/u);
  for(const p of [path.join(env.XDG_RUNTIME_DIR,env.WAYLAND_DISPLAY),env.NIRI_SOCKET]){
    const s=sync.lstatSync(p);assert.ok(s.isSocket()&&s.uid===uid);
  }
  assert.match(env.REFSHELF_NIRI_CONTAINER,/^[0-9a-f]{64}$/u);
  assert.match(env.REFSHELF_NIRI_IMAGE,/^sha256:[0-9a-f]{64}$/u);
  const c=JSON.parse(cmd('/usr/bin/docker',['inspect',env.REFSHELF_NIRI_CONTAINER]))[0];
  assert.equal(c.Id,env.REFSHELF_NIRI_CONTAINER);assert.equal(c.Image,env.REFSHELF_NIRI_IMAGE);
  assert.equal(c.Config.User,uid+':'+process.getgid());assert.equal(c.State.Running,true);
  assert.equal(c.HostConfig.Privileged,false);assert.equal(c.HostConfig.NetworkMode,'none');
  assert.equal(c.HostConfig.ReadonlyRootfs,true);assert.ok(c.HostConfig.CapDrop.includes('ALL'));
  assert.ok(c.HostConfig.SecurityOpt.some(x=>x==='no-new-privileges'||x==='no-new-privileges=true'));
  assert.deepEqual(c.Mounts.filter(m=>m.Type==='bind').map(m=>[m.Source,m.Destination]),[[env.XDG_RUNTIME_DIR,'/runtime']]);
  assert.ok(!c.HostConfig.Devices?.length&&!c.HostConfig.DeviceRequests?.length);
  const msg=what=>JSON.parse(cmd('/usr/bin/docker',['exec','-e','NIRI_SOCKET=/runtime/'+path.basename(env.NIRI_SOCKET),c.Id,'niri','msg','--json',what]));
  const outputs=msg('outputs');assert.ok(Object.keys(outputs).length===1,'Expected single nested Niri output');
  return {run,msg};
}
async function scopedRegularFile(base,candidate){
  const absolute=path.resolve(candidate),prefix=path.resolve(base)+path.sep;
  assert.ok(absolute===candidate&&absolute.startsWith(prefix),'Fixture path escaped its own directory');
  const resolved=await fs.realpath(absolute);assert.equal(resolved,absolute,'Fixture path is not canonical');
  assert.ok((await fs.lstat(resolved)).isFile(),'Fixture path is not a regular file');
  return resolved;
}
async function main(){
  const {run,msg}=guard();
  const pkg=await fs.realpath(process.argv[2]||'');
  assert.ok(pkg.startsWith(path.join(root,'.local/p11-linux')+path.sep)&&/\/extracted\/RefShelf-[^/]+-linux-x64-preview$/u.test(pkg));
  const build=JSON.parse(await fs.readFile(path.join(pkg,'BUILD-INFO.json'),'utf8'));
  assert.equal(build.kind,'Linux x64 development preview');assert.equal(build.source_dirty,false);
  assert.equal(build.source_commit,cmd('git',['rev-parse','HEAD'],{cwd:root}).trim());
  const cli=path.join(pkg,'resources/refshelf'),electron=path.join(pkg,'RefShelf');
  const parse=args=>JSON.parse(cmd(cli,[...args,'--json']));
  const fixtures=path.join(run,'fixtures'),library=path.join(run,'library'),profile=path.join(run,'profile');
  await fs.mkdir(fixtures,{mode:0o700});await fs.mkdir(profile,{mode:0o700});
  const file=path.join(fixtures,'native niri #%.png'),bytes=fixturePng(16,12,[12,34,56,255]);
  await fs.writeFile(file,bytes,{mode:0o600,flag:'wx'});
  const info=parse(['library','init',library]),item=parse(['import',library,file]).added[0];
  assert.ok(typeof item.own_path==='string'&&!path.isAbsolute(item.own_path));
  const owned=await scopedRegularFile(library,path.resolve(library,item.own_path));assert.equal(sha(await fs.readFile(owned)),sha(bytes));
  await fs.writeFile(path.join(profile,'last-library.json'),JSON.stringify({directory:library,id:info.library_id}),{mode:0o600,flag:'wx'});
  const trace=path.join(run,'electron-wayland.log'),wrapper=path.join(run,'launch-electron.sh');
  await fs.writeFile(wrapper,'#!/bin/bash\nset -euo pipefail\nexec "$REFSHELF_TEST_ELECTRON" "$@" 2> >(tee -a "$REFSHELF_TEST_WAYLAND_TRACE" >&2)\n',{mode:0o700,flag:'wx'});
  const app=await require('playwright')._electron.launch({executablePath:wrapper,cwd:pkg,
    env:{...process.env,REFSHELF_TEST_ELECTRON:electron,REFSHELF_TEST_WAYLAND_TRACE:trace,WAYLAND_DEBUG:'client'},
    args:['--user-data-dir='+profile,'--ozone-platform=wayland'],chromiumSandbox:true,timeout:30000});
  try{
    const page=await app.firstWindow();page.setDefaultTimeout(20000);
    const errors=[];page.on('pageerror',e=>errors.push(e.message));
    await page.waitForURL('refshelf://app/index.html');
    const tile=page.locator('[data-item-id="'+item.id+'"]');await tile.waitFor({state:'visible'});
    await tile.locator('.thumb img').evaluate(img=>img.decode());
    const native=await app.evaluate(({app,BrowserWindow})=>({packed:app.isPackaged,ozone:app.commandLine.getSwitchValue('ozone-platform'),noSandbox:app.commandLine.hasSwitch('no-sandbox'),display:process.env.DISPLAY||null,sandbox:BrowserWindow.getAllWindows()[0].webContents.getLastWebPreferences().sandbox}));
    assert.deepEqual(native,{packed:true,ozone:'wayland',noSandbox:false,display:null,sandbox:true});
    assertWaylandTrace(await fs.readFile(trace,'utf8'));
    let windows;
    for(let i=0;i<50;i++){
      windows=msg('windows');if(windows.some(w=>w.app_id==='refshelf'))break;
      await new Promise(resolve=>setTimeout(resolve,100));
    }
    const views=windows.filter(w=>w.app_id==='refshelf');assert.equal(views.length,1,'Expected a unique RefShelf window in actual Niri IPC');
    console.log('PASS Niri nested: sandboxed packaged Electron gallery, real Wayland registry and xdg surface commit, unique Niri IPC RefShelf window.');
    assert.equal(sha(await fs.readFile(await scopedRegularFile(fixtures,file))),sha(bytes));assert.equal(sha(await fs.readFile(await scopedRegularFile(library,owned))),sha(bytes));
    assert.equal(parse(['library','check',library]).integrity,'ok');assert.deepEqual(errors,[]);
    console.log('PASS Niri nested: original and imported SHA-256 verified; library integrity ok. No keyboard, clipboard, drag/drop, GPU or real TTY acceptance claimed.');
  }finally{await app.close();}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
