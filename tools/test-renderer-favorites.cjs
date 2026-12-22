'use strict';
// Run with Node on Windows after root npm ci and isolated apps/desktop Vite build.
// No personal library, system clipboard or current app involved.
const { chromium } = require('playwright');
const http = require('node:http');
const fs = require('node:fs/promises');
const path = require('node:path');
const assert = require('node:assert/strict');

async function fakeBridge(page,options) {
 await page.addInitScript((options) => {
  let revision=1, onChange;
  const cards=Array.from({length:1200},(_,i)=>({id:'i'+i,name:'Fixture '+i,
   media_type:'jpeg',state:'available',byte_size:1,note:'',favorite:i===0,tags:i===0&&options.tag?['t1']:[],collections:[]}));
  const image='data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="146" height="80"><rect width="100%" height="100%" fill="red"/></svg>');
  const results=(items,start,limit,prior=false)=>({
   items:items.slice(start,start+limit).map(i=>({...i})),total:items.length,catalog_revision:revision,
   previous_page:prior&&start?{limit,cursor:{before:start}}:null,
   next_page:!prior&&start+limit<items.length?{limit,cursor:start+limit}:null
  });
  let unread=!!options.notice;
  const state={writes:[],reads:[],thumbs:[],searches:[],eventDelay:0,emit:n=>onChange?.({catalog_revision:n}),revise:()=>onChange?.({catalog_revision:++revision})};window.fixture=state;
  window.refshelf={
   onConnectionLost(){return()=>{}},
   onCatalogChanged(fn){onChange=fn;return()=>{onChange=null}},
   async pickLibrary(){return {id:'fake-library',catalog_revision:revision}},
   async prepareMediaDrag(){return {token:'mock',failed:[]}},
   async request(method,p={}){
    if(method==='library.info')return {id:'fake-library',catalog_revision:revision};
    if(method==='catalog.search'||method==='catalog.selection'){
     state.searches.push({edge:p.edge,page:p.page,revision,favorite:p.query.favorite});
     const favorite=p.query.favorite?cards.filter(i=>i.favorite):cards;
     const rows=p.query.include.length?favorite.filter(i=>p.query.include.every(t=>i.tags.includes(t))):favorite;
     const limit=p.page?.limit??72;
     if(p.edge==='last'||p.page?.cursor?.before!==undefined){
      const end=p.edge==='last'?rows.length:p.page.cursor.before;
      return results(rows,Math.max(0,end-limit),Math.min(limit,end),true);
     }
     return results(rows,p.page?.cursor??0,limit);
    }
    if(method==='tag.list')return options.tag?[{id:'t1',name:'Референс'}]:[];
    if(method==='notification.list')return options.notice?[{id:'n1',card_id:'i0',kind:'rediscovered',path:'x',unread,created_at:''}]:[];
    if(method==='notification.read'){
     state.reads.push(p.id);await new Promise(r=>setTimeout(r,520));unread=false;
     return {read:p.id}; // simulate notification-only acknowledgement with unchanged revision
    }
    if(method==='item.assign'){
     let affected=0;
     for(const id of p.ids){
      const card=cards[Number(id.slice(1))];
      const tags=card.tags.filter(t=>!p.patch.remove_tags?.includes(t));
      affected+=card.tags.length-tags.length;card.tags=tags;
     }
     if(affected){const updated=++revision;setTimeout(()=>onChange?.({catalog_revision:updated}),0)}
     return {affected};
    }
    if(method==='item.info')return {...cards[Number(p.id.slice(1))]};
    if(method==='item.thumbnail'){
     const at=revision;state.thumbs.push({id:p.id,revision:at});
     await new Promise(r=>setTimeout(r,at===1?10:230));
     return {url:image+'#r'+at,media_type:'image'};
    }
    if(method==='item.preview'){
     const at=revision;await new Promise(r=>setTimeout(r,at===1?10:230));
     return {url:image+'#v'+at,media_type:'image'};
    }
    if(method==='item.edit'){
     const card=cards[Number(p.id.slice(1))];card.favorite=p.favorite;state.writes.push({...p});
     const updated=++revision;setTimeout(()=>onChange?.({catalog_revision:updated}),state.eventDelay);
     return {...card};
    }
    return [];
   }
  };
 },options);
}

(async()=>{
 let browser;
 const out=path.resolve(process.argv[2]||'apps/desktop/dist');
 const server=http.createServer(async(req,res)=>{
  try{
   const file=path.join(out,req.url==='/'?'index.html':req.url);
   const mime={'.html':'text/html','.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'application/octet-stream';
   res.setHeader('content-type',mime);res.end(await fs.readFile(file));
  }catch{res.writeHead(404).end()}
 });
 await new Promise(r=>server.listen(0,'127.0.0.1',r));
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const allErrors=[];
  async function run(name,test,options={}){
   if(process.env.RS_RENDERER_CASE&&!name.includes(process.env.RS_RENDERER_CASE))return;
   const page=await browser.newPage({viewport:{width:1440,height:940}});
   page.setDefaultTimeout(5000);
   try{
    await fakeBridge(page,options);await page.goto('http://127.0.0.1:'+server.address().port);
    await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
    await page.locator('[data-item-id=i0] img').waitFor();
    await test(page);
    console.log('PASS '+name);
   }catch(error){allErrors.push(error);console.error('FAIL '+name+' '+error.message)}
   finally{await page.close()}
  }
  await run('active favorite is filled, off and back on keep gallery and inspector thumbnails',async page=>{
   const tile=page.locator('[data-item-id=i0]');await tile.click();
   const pressed=page.getByRole('button',{name:'Убрать из избранного',exact:true});
   const unpressed=page.getByRole('button',{name:'В избранное',exact:true});
   await page.locator('.inspector-preview img').waitFor();
   const failures=[];
   const fill=()=>pressed.locator('svg').evaluate(el=>getComputedStyle(el).fill);
   if(await fill()==='none')failures.push('favorite star was not visibly filled');
   await page.evaluate(()=>{
    const refs=['[data-item-id=i0] .thumb','.inspector-preview'];
    window.fixture.gaps=[];
    const watch=new MutationObserver(()=>{
     for(const sel of refs)if(!document.querySelector(sel+' img'))window.fixture.gaps.push(sel);
    });
    watch.observe(document.body,{childList:true,subtree:true,attributes:true,attributeFilter:['src']});
   });
   await pressed.click();await unpressed.waitFor();
   await page.waitForFunction(()=>window.fixture.thumbs.some(x=>x.revision===2));
   await page.waitForFunction(()=>document.querySelector('[data-item-id=i0] img')?.src.includes('#r2'));
   assert.equal(await tile.locator('.star-mark').count(),0);
   await unpressed.click();await pressed.waitFor();
   await page.waitForFunction(()=>document.querySelector('[data-item-id=i0] img')?.src.includes('#r3'));
   await tile.locator('.star-mark').waitFor();
   const state=await page.evaluate(()=>window.fixture);
   assert.deepEqual(state.writes,[{id:'i0',favorite:false},{id:'i0',favorite:true}]);
   assert.equal(await tile.getAttribute('aria-selected'),'true');
   if(state.gaps.length)failures.push('loaded thumbnail disappeared during revision refresh: '+[...new Set(state.gaps)].join(', '));
   assert.deepEqual(failures,[]);
  });
  await run('favorite in End tail keeps selected card and scroll',async page=>{
   await page.locator('[data-item-id=i0]').click();await page.keyboard.press('End');
   await page.waitForFunction(()=>document.activeElement?.dataset.itemId==='i1199');
   const node=page.locator('[data-item-id=i1199]');
   const scroll=()=>page.locator('.gallery-scroll').evaluate(el=>el.scrollTop);
   const start=await scroll();assert.ok(start>500);
   await page.keyboard.press('f');
   await page.waitForFunction(()=>window.fixture.searches.some(s=>s.revision===2));
   await page.waitForTimeout(330);
   assert.equal(await node.count(),1,'same-query refresh dropped the End segment');
   assert.equal(await node.getAttribute('aria-selected'),'true');
   assert.equal(await node.locator('.star-mark').count(),1);
   assert.ok(Math.abs((await scroll())-start)<8,'favorite action moved the gallery scroll');
  });
  await run('open full preview remains painted when the catalog revision changes',async page=>{
   await page.locator('[data-item-id=i0]').dblclick();
   await page.locator('.large-media img').waitFor();
   await page.evaluate(()=>{
    window.fixture.previewGaps=0;
    new MutationObserver(()=>{
     if(!document.querySelector('.large-media img'))window.fixture.previewGaps++;
    }).observe(document.querySelector('.large-media'),{childList:true,subtree:true});
    window.fixture.revise();
   });
   await page.waitForFunction(()=>document.querySelector('.large-media img')?.src.includes('#v2'));
   assert.equal(await page.evaluate(()=>window.fixture.previewGaps),0,'full preview disappeared while refreshed');
  });
  await run('unfavorite after Ctrl+A does not leave a hidden Delete target in effective Favorites',async page=>{
   await page.getByRole('button',{name:'Избранное',exact:true}).click();
   await page.waitForFunction(()=>window.fixture.searches.some(s=>s.favorite));
   await page.locator('[data-item-id=i0]').click();
   await page.keyboard.press('Control+a');await page.waitForFunction(()=>window.fixture.searches.some(s=>s.page?.limit===500));
   await page.keyboard.press('f');
   await page.waitForFunction(()=>!document.querySelector('[data-item-id=i0]'));
   await page.getByRole('button',{name:'Избранное',exact:true}).focus();
   await page.keyboard.press('Delete');
   assert.equal(await page.locator('dialog[open]').count(),0,'hidden unfavorited item still appears in Delete confirmation');
   assert.equal(await page.locator('.inspector .file-title').count(),0,'unfavorited item remains active outside filtered results');
  });
  await run('same acknowledged mutation reconciles just once and ignores stale revision',async page=>{
   await page.locator('[data-item-id=i0]').click();await page.evaluate(()=>{window.fixture.eventDelay=400});
   await page.keyboard.press('f');
   await page.waitForFunction(()=>window.fixture.searches.some(s=>s.revision===2));
   await page.waitForTimeout(620);
   assert.equal(await page.evaluate(()=>window.fixture.searches.filter(s=>s.revision===2).length),1,'mutation and event caused duplicate searches');
   await page.evaluate(()=>window.fixture.emit(1));await page.waitForTimeout(180);
   assert.equal(await page.evaluate(()=>window.fixture.searches.filter(s=>s.revision===2).length),1,'an old event caused another refresh');
   await page.evaluate(()=>window.fixture.revise());
   await page.waitForFunction(()=>window.fixture.searches.some(s=>s.revision===3));
  });
  for(const tail of [false,true])await run('restored '+(tail?'tail':'head')+' emits normal 72-row continuation after custom 500+4 refresh',async page=>{
   const g=page.locator('.gallery-scroll');
   if(tail){await page.locator('[data-item-id=i0]').click();await page.keyboard.press('End');await page.waitForFunction(()=>document.activeElement?.dataset.itemId==='i1199')}
   for(let i=1;i<=6;i++){
    const cursor=tail?1200-72*i:72*i;
    await g.evaluate((el,toTop)=>{el.scrollTop=toTop?0:el.scrollHeight;el.dispatchEvent(new Event('scroll'))},tail);
    await page.waitForFunction(({cursor,tail})=>window.fixture.searches.some(s=>(tail?s.page?.cursor?.before:s.page?.cursor)===cursor),{cursor,tail});
    await page.waitForTimeout(75);
   }
   const visible=await g.locator('[data-item-id]').evaluateAll((els)=>els.find(el=>{const r=el.getBoundingClientRect(),scroll=el.closest('.gallery-scroll').getBoundingClientRect();return r.top>=scroll.top+10&&r.bottom<=scroll.bottom-15})?.dataset.itemId);
   assert.ok(visible);
   await page.locator('[data-item-id="'+visible+'"]').click();await page.keyboard.press('f');
   const continuation=tail?696:504;
   await page.waitForFunction(t=>window.fixture.searches.some(s=>s.revision===2&&(t?s.page?.cursor?.before:s.page?.cursor)===(t?700:500)),tail);
   await g.evaluate((el,toTop)=>{el.scrollTop=toTop?0:el.scrollHeight;el.dispatchEvent(new Event('scroll'))},tail);
   await page.waitForFunction(({continuation,tail})=>window.fixture.searches.some(s=>s.revision===2&&(tail?s.page?.cursor?.before:s.page?.cursor)===continuation),{continuation,tail});
   const emitted=await page.evaluate(({continuation,tail})=>window.fixture.searches.find(s=>s.revision===2&&(tail?s.page?.cursor?.before:s.page?.cursor)===continuation).page.limit,{continuation,tail});
   assert.equal(emitted,72,'gallery inherited maintenance chunk limit');
  });
  await run('notification acknowledgement sends one write and no redundant catalog refresh',async page=>{
   const tile=page.locator('[data-item-id=i0]');await tile.locator('.rs-rediscovered').waitFor();
   await tile.dblclick();await page.getByRole('dialog').waitFor();
   await page.keyboard.press('Escape');
   await tile.dblclick();await page.getByRole('dialog').waitFor();
   await page.waitForTimeout(730);
   const state=await page.evaluate(()=>window.fixture);
   assert.deepEqual(state.reads,['n1']);
   assert.equal(state.searches.length,1);
   await page.keyboard.press('Escape');
   assert.equal(await tile.locator('.rs-rediscovered').count(),0);
  },{notice:true});
  await run('removing a required tag disarms only filtered selection before Delete',async page=>{
   const search=page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам'});
   await search.fill('Референс');await search.press('Enter');
   await page.waitForFunction(()=>document.querySelector('[data-item-id=i0]')&&!document.querySelector('[data-item-id=i1]'));
   await page.locator('[data-item-id=i0]').click();
   await page.keyboard.press('Control+a');await page.waitForFunction(()=>window.fixture.searches.some(s=>s.page?.limit===500));
   await page.getByRole('button',{name:'Снять тег Референс',exact:true}).click();
   await page.waitForFunction(()=>!document.querySelector('[data-item-id=i0]'));
   await page.getByRole('button',{name:'Избранное',exact:true}).focus();
   await page.keyboard.press('Delete');
   assert.equal(await page.locator('dialog[open]').count(),0);
  },{tag:true});
  if(allErrors.length)throw new Error(allErrors.length+' renderer regressions failed');
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
})().catch(error=>{console.error(error.message);process.exitCode=1;});
