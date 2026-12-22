'use strict';
const {chromium}=require('playwright'),fs=require('node:fs/promises'),http=require('node:http'),path=require('node:path'),assert=require('node:assert/strict');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
(async()=>{
 let browser;const server=http.createServer(async(req,res)=>{try{
  const file=path.join(out,req.url==='/'?'index.html':req.url);res.setHeader('content-type',{'.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'text/html');res.end(await fs.readFile(file))
 }catch{res.writeHead(404).end()}});
 await new Promise(r=>server.listen(0,'127.0.0.1',r));
 try {
  browser=await chromium.launch({channel:'msedge',headless:true});const failures=[];
  for(const [width,height,total] of [[1440,940,1],[1440,940,512],[340,640,512]]){
   const page=await browser.newPage({viewport:{width,height},reducedMotion:'reduce'});page.setDefaultTimeout(4500);
   try{
    await page.addInitScript(count=>{
     let observe,finish;
     const test={started:false,emit:data=>observe?.(data),complete:result=>finish(result)};window.fixture=test;
     window.refshelf={
      onConnectionLost(){return()=>{}},onCatalogChanged(){return()=>{}},onImportProgress(fn){observe=fn;return()=>{observe=null}},
      async pickLibrary(){return {id:'sample-library',catalog_revision:1}},
      async pickImportFiles(){return Array.from({length:count},(_,i)=>({name:i===0?'Very_long_name_'.repeat(14)+'abc.mp4':'fixture-'+i+'.jpg',handle:'h'+i,previewUrl:null,media_type:i===0?'video':'image'}))},
      async releaseImportFiles(){},
      async request(method){
       if(method==='library.info')return {id:'sample-library',catalog_revision:1};
       if(method==='catalog.search')return {items:[],total:0,next_page:null,catalog_revision:1};
       if(method==='item.import'){test.started=true;return new Promise(resolve=>{finish=resolve})}
       return [];
      }
     };
    },total);
    await page.goto('http://127.0.0.1:'+server.address().port);
    await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
    if(width<420)await page.getByRole('button',{name:'Закрыть свойства',exact:true}).click();
    await page.getByRole('button',{name:'＋ Импорт',exact:true}).click();
    const dialog=page.locator('dialog[open]');
    await dialog.getByRole('button',{name:'Добавить',exact:true}).click();
    await page.waitForFunction(()=>window.fixture.started);
    const results=await page.evaluate(async(count)=>{
     const frame=()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)));
     const names=['dialog[open]','.rs-import-progress','.rs-import-progress > progress','.rs-import-progress-stage progress'];
     const snapshot=()=>names.map(selector=>{
      const e=document.querySelector(selector);const b=e?.getBoundingClientRect();
      return b?{x:b.x,y:b.y,w:b.width,h:b.height}:null;
     });
     const state=()=>({
      batch:document.querySelector('.rs-import-progress > progress')?.getAttribute('value'),
      stage:document.querySelector('.rs-import-progress-stage progress')?.getAttribute('value'),
      status:document.querySelector('.rs-import-progress-status')?.textContent,
      stageVisible:getComputedStyle(document.querySelector('.rs-import-progress-stage progress')||document.body).visibility==='visible'&&!!document.querySelector('.rs-import-progress-stage progress')
     });
     const events=[
      {phase:'starting',file_index:0,completed_files:0},
      {phase:'hashing',file_index:0,completed_files:0,bytes_done:3,bytes_total:68719476736},
      {phase:'copying',file_index:0,completed_files:0,bytes_done:34359738368,bytes_total:68719476736},
      {phase:'verifying',file_index:0,completed_files:0,bytes_done:68719476736,bytes_total:68719476736},
      {phase:'validating',file_index:0,completed_files:0},
      {phase:'saving',file_index:count-1,completed_files:count-1},
      {phase:'finished',file_index:count-1,completed_files:count},
     ];
     await frame();const measurements=[{phase:'initial',boxes:snapshot(),state:state()}];
     const list=document.querySelector('.import-files');
     for(const e of events){
      window.fixture.emit({...e,total_files:count});await frame();measurements.push({phase:e.phase,boxes:snapshot(),state:state()});
      if(e.phase==='copying'){
       for(let i=1;i<=30;i++)window.fixture.emit({...e,total_files:count,bytes_done:e.bytes_done+i*1024});
       await frame();measurements.push({phase:'rapid',boxes:snapshot(),state:state()});
      }
     }
     return {measurements,stableList:document.querySelector('.import-files')===list,names};
    },total);
    const initial=results.measurements[0].boxes;const changes=[];let maxDelta=0;
    for(const entry of results.measurements)entry.boxes.forEach((box,i)=>{
     if(!initial[i]||!box){changes.push(entry.phase+':'+results.names[i]+' missing/layout slot');return}
     const delta=Math.max(...Object.keys(box).map(k=>Math.abs(box[k]-initial[i][k])));
     maxDelta=Math.max(maxDelta,delta);
     if(delta>1)changes.push(entry.phase+':'+results.names[i]+' shifted by '+delta.toFixed(2)+'px');
    });
    assert.deepEqual(changes,[],width+'px viewport / '+total+' files');
    assert.equal(results.stableList,true);
    const copies=results.measurements.find(r=>r.phase==='copying');
    const terminal=results.measurements.at(-1);
    assert.equal(copies.state.stage,'34359738368');
    assert.equal(copies.state.stageVisible,true);
    assert.equal(results.measurements.find(r=>r.phase==='rapid').state.stage,'34359769088');
    assert.equal(results.measurements.find(r=>r.phase==='validating').state.stageVisible,false);
    assert.equal(terminal.state.batch,String(total-1),'batch must hold its actual pre-completion value');
    assert.ok(terminal.state.status.includes(total+' из '+total),'truthful terminal processed count');
    await page.evaluate(()=>window.fixture.complete({added:[{id:'one'}],promoted:[],duplicate:[],failed:[]}));
    await dialog.waitFor({state:'hidden'});
    console.log('PASS stable dialog and both bar geometries: '+width+'×'+height+', '+total+' files, max delta '+maxDelta.toFixed(2)+'px');
   }catch(e){failures.push(e);console.error('FAIL '+width+'×'+height+' '+total+' files: '+e.message)}
   finally{await page.close()}
  }
  if(failures.length)throw Error(failures.length+' import layout case(s) failed');
 }finally{await browser?.close();await new Promise(r=>server.close(r))}
})().catch(e=>{console.error(e.message);process.exitCode=1;});
