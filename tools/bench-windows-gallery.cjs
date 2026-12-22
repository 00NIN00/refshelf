// Usage: node tools/bench-windows-gallery.cjs <portable-directory> [1000,10000]
// Real Windows Electron and Rust. Only fresh synthetic temp libraries; no user input or clipboard.
'use strict';
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { spawn, execFileSync } = require('node:child_process');
const { DatabaseSync } = require('node:sqlite');
const { setTimeout: sleep } = require('node:timers/promises');
const { performance } = require('node:perf_hooks');

const packageDir = path.resolve(process.argv[2] ?? '');
const optimized = process.env.RS_EXPECT_THUMBNAILS === '1';
const sizes = (process.argv[3] ?? '1000,10000').split(',').map(Number);
if (!process.argv[2] || sizes.some(n => !Number.isInteger(n) || n < 1000 || n > 100000))
  throw Error('Usage: node tools/bench-windows-gallery.cjs <portable-directory> [1000,10000,100000]');
const cli = path.join(packageDir, 'resources', 'refshelf.exe');
const exe = path.join(packageDir, 'RefShelf.exe');
for (const file of [cli, exe]) if (!fs.statSync(file).isFile()) throw Error('Missing portable executable');
const assets = path.resolve(__dirname, '../work/assets');
const fixture = ['photo-1441974231531-c6227db76b6e.jpg', 'photo-1464822759023-fed622ff2c3b.jpg',
  'photo-1470770841072-f978cf4d019e.jpg', 'orbit.gif', 'flower.mp4'];
const originals = fixture.map(name => ({ name, data: fs.readFileSync(path.join(assets, name)) }));
const parent = fs.mkdtempSync(path.join(os.tmpdir(), 'RefShelf-P09-bench-'));
const stats = values => {
  const v = [...values].sort((a,b) => a-b);
  const p = q => Math.round(v[Math.max(0, Math.ceil(v.length*q)-1)]*10)/10;
  return { samples:v.length, p50:p(.5), p95:p(.95) };
};
const mib = b => Math.round(b/104857.6)/10;
const id = i => i.toString(16).padStart(32, '0');
const runCli = (...args) => execFileSync(cli, [...args,'--json'], {encoding:'utf8', windowsHide:true, timeout:30000});

function seed(n, lib) {
  fs.mkdirSync(lib);
  runCli('library','init',lib);
  const importStart = performance.now();
  const imported = JSON.parse(runCli('import',lib,...originals.slice(0,4).map(f=>path.join(assets,f.name))));
  const importMs = Math.round(performance.now()-importStart);
  const db = new DatabaseSync(path.join(lib,'catalog.sqlite'));
  const genuine = db.prepare('select id,name from cards').all();
  if (genuine.length !== 4) throw Error('Expected four distinct imported media: '+JSON.stringify(imported));
  const insert = db.prepare('insert into cards(id,name,note,favorite,media_type,byte_size,created_at,state,own_path,fingerprint) values(?,?,?,?,?,?,?,?,?,?)');
  const annotate = db.prepare('update cards set name=?,created_at=? where id=?');
  const tag = 'feed0', tag2 = 'feed1';
  const assign = db.prepare('insert into card_tags(card_id,tag_id) values(?,?)');
  db.exec('BEGIN;');
  db.prepare('insert into tags(id,name,normalized_name) values(?,?,?),(?,?,?)').run(tag,'Benchtag','benchtag',tag2,'Blocked','blocked');
  genuine.forEach((f,i)=>annotate.run('z-fixture-'+i+path.extname(f.name),'2099-01-01 00:00:00',f.id));
  const video = originals[4].data;
  const rel = 'media/z-fixture-4.mp4';
  fs.writeFileSync(path.join(lib,rel),video,{flag:'wx'});
  insert.run(id(n),'z-fixture-4.mp4','',0,'mp4',video.length,'2099-01-02 00:00:00','available',rel,createHash('sha256').update(video).digest('hex'));
  for (let i=1;i<=n-5;i++) {
    // Metadata-only unavailable rows make scaling independent of the number of actual media files.
    const name = 'bench-'+('000000'+i).slice(-6)+(i%7===0?'-needle':'')+'.'+(i%3===0?'gif':'jpg');
    insert.run(id(i),name,'synthetic '+(i%31),i%13===0?1:0,i%3===0?'gif':'jpeg',16500+i,
      new Date(Date.UTC(2020,0,1)+i*1000).toISOString(),'missing',null,null);
    if(i%11===0) assign.run(id(i),tag);
    if(i%17===0) assign.run(id(i),tag2);
  }
  db.exec('COMMIT;'); db.close();
  return {import_count:genuine.length, import_cli_ms:importMs, import_source_bytes:originals.slice(0,4).reduce((a,f)=>a+f.data.length,0)};
}

async function measure(n) {
  const task = fs.mkdtempSync(path.join(parent,'records-'+n+'-'));
  const lib = path.join(task,'library'), profile = path.join(task,'profile');
  const importResult = seed(n,lib);
  const child = spawn(exe,['--inspect=127.0.0.1:0','--user-data-dir='+profile,'--disable-backgrounding-occluded-windows'],
    {cwd:packageDir, windowsHide:true, stdio:['ignore','ignore','pipe']});
  let ws, normal = false;
  const exited = new Promise(r=>child.once('exit',r));
  const watchdog = setTimeout(()=>child.kill(),n>10000?150000:80000);
  try {
    let stderr='';
    const url = await Promise.race([new Promise((resolve,reject)=>{
      child.once('error',reject); child.stderr.on('data', data=>{
        stderr+=data.toString();
        const match=stderr.match(/ws:\/\/127\.0\.0\.1:\d+\/[0-9a-f-]+/);
        if(match) resolve(match[0]);
      });
    }),exited.then(code=>{throw Error('Electron exited early: '+code+' '+stderr)}),sleep(12000).then(()=>{throw Error('No loopback inspector')})]);
    ws=new WebSocket(url);
    await new Promise((ok,no)=>{ws.addEventListener('open',ok,{once:true});ws.addEventListener('error',no,{once:true})});
    let next=0;
    const pending = new Map();
    ws.addEventListener('message',e=>{const m=JSON.parse(e.data), d=pending.get(m.id);if(d){pending.delete(m.id);m.error?d.reject(Error(JSON.stringify(m.error))):d.resolve(m.result)}});
    ws.addEventListener('close',()=>{for(const d of pending.values())d.reject(Error('Electron inspector closed'));pending.clear()});
    const rpc=(method,params)=>new Promise((resolve,reject)=>{
      const id=++next;pending.set(id,{resolve,reject});ws.send(JSON.stringify({id,method,params}));
    });
    const main=async expression=>{
      const r=await rpc('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
      if(r.exceptionDetails)throw Error(r.result?.description||JSON.stringify(r.exceptionDetails));
      return r.result.value;
    };
    for(let i=0;i<60&&!await main('!!process.mainModule');i++)await sleep(100);
    await main('globalThis.benchE=process.mainModule.require("electron");true');
    const actualProfile=await main('benchE.app.getPath("userData")');
    if(path.normalize(actualProfile).toLowerCase()!==path.normalize(profile).toLowerCase())throw Error('Disposable Electron profile not selected');
    await main('benchE.dialog.showOpenDialog=async()=>({canceled:false,filePaths:['+JSON.stringify(lib)+']});true');
    const ui=s=>main('globalThis.benchW?.webContents.executeJavaScript('+JSON.stringify(s)+')');
    const waitMain=async (expr,run,timeout=14000)=>{
      for(let t=performance.now();performance.now()-t<timeout;){if(await run(expr))return;await sleep(35)}
      throw Error('Timed out: '+expr);
    };
    await waitMain('(globalThis.benchW=benchE.BrowserWindow.getAllWindows()[0])!=null',main);
    await main('benchW.hide();benchW.setContentSize(1320,850);benchW.webContents.setBackgroundThrottling(false);true');
    const dbg=async (name,args={})=>main('benchW.webContents.debugger.sendCommand('+JSON.stringify(name)+','+JSON.stringify(args)+')');
    await main('globalThis.benchNet=[];benchW.webContents.debugger.attach("1.3");benchW.webContents.debugger.on("message",(_,event,params)=>{if(["Network.responseReceived","Network.loadingFinished","Network.loadingFailed"].includes(event)){benchNet.push([event,params]);if(benchNet.length>5000)benchNet.shift()}});true');
    await dbg('Network.enable');
    await dbg('Performance.enable');
    const button=label=>'[...document.querySelectorAll("button")].find(b=>b.textContent.trim()==='+JSON.stringify(label)+')';
    const waitUi=(expr, timeout)=>waitMain('Boolean('+expr+')',ui,timeout);
    const click=async selector=>{await waitUi(selector);await ui(selector+'.click()')};
    const cards='document.querySelectorAll(".media-card")';
    await click(button('Открыть библиотеку'));
    await waitUi(cards+'.length>0');
    // Count Chromium transfers as evidence of original data requested: loadingFinished reports transport bytes;
    // for custom schemes this may be 0, so include Response payload lengths when the header is supplied.
    await waitUi('document.querySelector(".media-card img")?.naturalWidth>0').catch(()=>{});
    await sleep(250);
    console.error('Initial render complete '+n);
    const initial=await main('benchNet');
    const mem=async ()=>{
      const {metrics}=await dbg('Performance.getMetrics');
      const p=metrics.find(x=>x.name==='JSHeapUsedSize');
      const process=await ui('performance.memory?.usedJSHeapSize??null');
      const pid=await main('benchW.webContents.getOSProcessId()');
      const wsBytes=await main('benchE.app.getAppMetrics().find(p=>p.pid==='+pid+')?.memory?.workingSetSize??null');
      return {js_heap_mib:p?mib(p.value):process?mib(process):null,renderer_working_set_mib:wsBytes?mib(wsBytes*1024):null};
    };
    const coldMemory=await mem();
    const searchBox='document.querySelector(".search input")';
    async function search(text, satisfied){
      return ui('new Promise((resolve,reject)=>{const s='+searchBox+';const t=performance.now();const set=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set;const f=()=>{if('+satisfied+'){o.disconnect();clearTimeout(timer);resolve(performance.now()-t)}};const o=new MutationObserver(f);const timer=setTimeout(()=>{o.disconnect();reject(Error("search result timeout"))},10000);o.observe(document.body,{subtree:true,childList:true,attributes:true,characterData:true});set.call(s,'+JSON.stringify(text)+');s.dispatchEvent(new Event("input",{bubbles:true}));})');
    }
    const queryMs=[];
    const isNeedle='document.querySelector(".media-card .media-name")?.textContent.includes("-needle")';
    const isFixture='document.querySelector(".media-card .media-name")?.textContent.startsWith("z-fixture")';
    for(let i=0;i<5;i++){
      queryMs.push(await search('needle',isNeedle));
      await search('',isFixture);
    }
    console.error('Search timings complete '+n);
    const sortMs=[];
    for (let i=0;i<5;i++) {
      await click('document.querySelector("button[title=Сортировка]")');
      const t=performance.now();
      await click(button('По имени А–Я'));
      await waitUi('document.querySelector(".media-card .media-name")?.textContent.startsWith("bench-")');
      sortMs.push(performance.now()-t);
      await click('document.querySelector("button[title=Сортировка]")');
      await click(button('Сначала новые'));
      await waitUi(isFixture);
    }
    console.error('Sort timings complete '+n);
    const key=(key,ctrl=false)=>ui('(()=>{const n=document.querySelector(".media-card");n.focus();n.dispatchEvent(new KeyboardEvent("keydown",{key:'+JSON.stringify(key)+',ctrlKey:'+ctrl+',bubbles:true,cancelable:true}));return true})()');
    let t=performance.now();
    await key('a',true);
    await waitUi('document.querySelector(".rs-selection")?.textContent.trim().endsWith('+JSON.stringify(' '+n)+')',30000);
    const selectMs=Math.round(performance.now()-t);
    t=performance.now();
    await key('End');
    const last = 'document.querySelector("[data-item-id=\''+id(1)+'\']")';
    await waitUi(last+'?.getAttribute("aria-selected")==="true"',n>10000?90000:25000);
    const endMs=Math.round(performance.now()-t);
    await waitUi('document.activeElement?.dataset.itemId==='+JSON.stringify(id(1)));
    const endFocusMs=Math.round(performance.now()-t);
    console.error('Select/End timings complete '+n);
    const scroll=await ui('new Promise(async resolve=>{const g=document.querySelector(".gallery-scroll");const max=g.scrollHeight-g.clientHeight;const frames=[];let peak=0;for(let i=0;i<32;i++){const started=performance.now();g.scrollTop=(i%2?(1-i/64):i/64)*max;g.dispatchEvent(new Event("scroll"));await new Promise(r=>setTimeout(r,16));const cards=document.querySelectorAll(".media-card");if(cards.length)cards[0].getBoundingClientRect();peak=Math.max(peak,cards.length);frames.push(performance.now()-started)}resolve({frames,peak,viewport:[g.clientWidth,g.clientHeight],scrollRange:max})})');
    const after=await mem();
    const beforeModal=await main('benchNet');
    const original=p=>p.response.url.startsWith('rs-media://local/')&&!p.response.url.includes('/thumb/');
    const thumbnail=p=>p.response.url.startsWith('rs-media://local/thumb/');
    const received = records=>records.filter(([name,p])=>name==='Network.responseReceived'&&p.response.url.startsWith('rs-media:')).map(([,p])=>p);
    const originalBefore=received(beforeModal).filter(original).length;
    if(optimized&&(originalBefore!==0||!received(initial).some(thumbnail)))throw Error('Optimized grid did not use only thumbnails');
    await key('Home');
    const jpeg='document.querySelector(".media-card[aria-label^=z-fixture][aria-label$=\\\'.jpg\\\']")';
    await waitUi(jpeg);
    await ui(jpeg+'.dispatchEvent(new KeyboardEvent("keydown",{key:" ",bubbles:true,cancelable:true}))');
    await waitUi('document.querySelector(".preview-dialog img")?.naturalWidth>0');
    const originalAfter=received(await main('benchNet')).filter(original).length;
    if(optimized&&originalAfter===0)throw Error('Explicit modal did not request original');
    const images = initial.filter(([name,p])=>name==='Network.responseReceived'&&p.response.url.startsWith('rs-media:')).map(([,p])=>p);
    const endById = new Map(initial.filter(([name])=>name==='Network.loadingFinished').map(([,p])=>[p.requestId,p.encodedDataLength]));
    const header = p => Number(Object.entries(p.response.headers).find(([k])=>k.toLowerCase()==='content-length')?.[1]??0);
    const result={records:n,real_media:5,...importResult,input_to_visible_ms:stats(queryMs),sort_to_visible_ms:stats(sortMs),select_all_ms:selectMs,end_dom_ms:endMs,end_focus_ms:endFocusMs,grid_originals_before_modal:originalBefore,media_originals_after_modal:originalAfter,
      cold_thumbnail_responses:images.filter(thumbnail).length,cold_original_responses:images.filter(original).length,grid_response_content_length:images.reduce((a,p)=>a+header(p),0),grid_reported_encoded_bytes:images.reduce((a,p)=>a+(endById.get(p.requestId)??0),0),
      scroll_step_ms:stats(scroll.frames),max_mounted_cards:scroll.peak,viewport:scroll.viewport,scroll_range_px:scroll.scrollRange,initial_memory:coldMemory,after_scroll_memory:after};
    console.log(JSON.stringify(result));
    await main('setTimeout(()=>benchE.app.quit(),80);true'); normal=true;ws.close();
    if(await exited!==0)throw Error('Electron did not close normally');
    return result;
  } finally {clearTimeout(watchdog);if(!normal){ws?.close();if(child.exitCode===null){child.kill();await exited}}}
}
(async()=>{
  console.log(JSON.stringify({package:path.basename(packageDir),os:os.release(),cpu:os.cpus()[0].model,logical_cores:os.cpus().length,fixture_root:parent}));
  for(const n of sizes) await measure(n);
})().catch(err=>{console.error(err.stack);process.exitCode=1});
