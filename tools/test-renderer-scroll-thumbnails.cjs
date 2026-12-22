'use strict';
// A synthetic 800-card catalog; measures actual image GETs, first-view and revisit paint.
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const {chromium}=require('playwright');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const mode=process.argv[3]||'measure';
const mime={'.html':'text/html','.js':'text/javascript','.css':'text/css'};
const image=Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIW2P4z8DwHwAFgAI/gydH2gAAAABJRU5ErkJggg==','base64');
const hits=[],waiting=[];
let active=0,peakActive=0,peakQueued=0,phase='init';
function pump(){
 while(active<2&&waiting.length){
  const next=waiting.shift();
  if(next.res.destroyed)continue;
  active++;peakActive=Math.max(peakActive,active);
  setTimeout(()=>{
   if(!next.res.destroyed)next.res.writeHead(200,{'Content-Type':'image/png','Cache-Control':'no-store','Content-Length':image.length}).end(image);
   active--;pump();
  },32);
 }
}
const server=http.createServer(async(req,res)=>{
 const match=/^\/thumb\/card-(\d+)(?:\?\d+)?$/u.exec(req.url);
 if(match){hits.push({phase,id:Number(match[1])});waiting.push({res});peakQueued=Math.max(peakQueued,waiting.length);pump();return;}
 try{
  if(req.url!=='/'&&!/^\/assets\/[A-Za-z0-9._-]+$/u.test(req.url)){res.writeHead(404).end();return;}
  const file=path.join(out,req.url==='/'?'index.html':req.url.slice(1));
  res.setHeader('content-type',mime[path.extname(file)]||'application/octet-stream');
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404).end()}
});
const delay=ms=>new Promise(resolve=>setTimeout(resolve,ms));
const percentile=(sample,p)=>[...sample].sort((a,b)=>a-b)[Math.ceil(sample.length*p)-1];
async function run(){
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:1320,height:850}});
  page.setDefaultTimeout(5000);
  await page.addInitScript(()=>{
   let rev=1,change;
   const cards=Array.from({length:800},(_,id)=>({
    id:'card-'+id,name:'Fixture '+id,media_type:'png',state:'available',byte_size:123,note:'',favorite:false,tags:[],collections:[],
    own_path:'media/'+id+'.png',fingerprint:'asset-'+id,
   }));
   delete cards[1].fingerprint;
   window.rsPerfFixture={grants:0,searchRevision:0,metadata(id){cards[id].note='Changed test note';rev++;change({catalog_revision:rev});},replace(id){cards[id].fingerprint='changed';rev++;change({catalog_revision:rev})}};
   window.refshelf={
    async pickLibrary(){return {id:'fixture',catalog_revision:rev}},
    onCatalogChanged(fn){change=fn;return ()=>{}},
    onConnectionLost(){return ()=>{}},
    async request(method,p={}){
     if(method==='library.info')return {id:'fixture',catalog_revision:rev};
     if(method==='catalog.search'){window.rsPerfFixture.searchRevision=rev;return {total:cards.length,next_page:null,items:cards.map(card=>({...card})),catalog_revision:rev};}
     if(method==='item.thumbnail'){
      window.rsPerfFixture.grants++;
      return {url:'/thumb/'+p.id+'?'+rev,media_type:'image'};
     }
     return [];
    },
   };
  });
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  const scroller=page.locator('.gallery-scroll');
  const paint=()=>page.evaluate(()=>{
   const el=document.querySelector('.gallery-scroll'),box=el.getBoundingClientRect();
   const nodes=Array.from(el.querySelectorAll('[data-item-id]'));
   const visible=nodes.filter(n=>{const r=n.getBoundingClientRect();return Math.min(r.bottom,box.bottom)-Math.max(r.top,box.top)>30});
   return {top:el.scrollTop,cardCount:nodes.length,visible:visible.length,painted:visible.filter(n=>{const i=n.querySelector('img');return i?.complete&&i.naturalWidth>0}).length};
  });
  const settle=async (top,label)=>{
   phase=label;
   const started=Date.now();
   if(top!==null)await scroller.evaluate((el,target)=>{el.scrollTop=target},top);
   do{
    const p=await paint();
    if((top===null||p.top===top)&&p.visible>=8&&p.painted===p.visible)return Date.now()-started;
    await delay(15);
   }while(Date.now()-started<6500);
   const p=await paint(); if(mode==='verify')throw Error('Timed out waiting for thumbnail paint: '+JSON.stringify({label,p,recent:hits.slice(-12)}));
   console.log(JSON.stringify({timeout:label,after:'6500ms',view:p}));return 6500;
  };
  await settle(null,'init');
  const shot=await paint(),timing={cold:[],warm:[]},firstWindowHit=hits.length;
  // Sweep briefly through middle viewports without letting them all load, then settle far away.
  phase='fast';
  for(let i=1;i<=12;i++){await scroller.evaluate((el,pos)=>{el.scrollTop=pos},i*1950);await delay(35);}
  timing.cold.push(await settle(26500,'cold0'));
  const closeStops=[25000,22000,18000,14000,10000,6000,2500];
  for(let i=0;i<closeStops.length;i++)timing.cold.push(await settle(closeStops[i],'cold'+(i+1)));
  for(const [i,top] of [0,25000,14000,2500,26500,10000,0].entries())timing.warm.push(await settle(top,'warm'+i));
  const stats={
   firstWindowHit,peakActive,peakQueued,initialMounted:shot.cardCount,finalMounted:(await paint()).cardCount,
   fastGETs:hits.filter(x=>x.phase==='fast').length,
   totalGETs:hits.length,warmGETs:hits.filter(x=>x.phase.startsWith('warm')).length,
   topRevisitGETs:hits.filter(x=>x.phase==='warm0').length,
   coldP95:percentile(timing.cold,.95),warmP95:percentile(timing.warm,.95),
   grants:await page.evaluate(()=>window.rsPerfFixture.grants),
  };
  console.log(JSON.stringify({stats,timing}));
  if(mode==='verify'){
   assert.equal(hits.filter(x=>x.phase==='warm0'&&x.id<12).length,0,'returning to first viewport repeated first-row requests');
   assert.ok(stats.finalMounted<64,'mounted too many cards');
   const image=page.locator('[data-item-id=card-0] img');
   const previous=await image.getAttribute('src');
   const unknown=page.locator('[data-item-id=card-1] img');
   const unknownPrevious=await unknown.getAttribute('src');
   let intercept;
   const pendingResponse=new Promise(resolve=>{intercept=resolve});
   const latestUnknown=/\/thumb\/card-1\?2$/u;
   await page.route(latestUnknown,route=>intercept(route));
   phase='metadata';
   await Promise.all([
    page.waitForFunction(()=>window.rsPerfFixture.searchRevision===2),
    page.waitForRequest(latestUnknown),
    page.evaluate(()=>window.rsPerfFixture.metadata(0)),
   ]);
   const stillChecking=await pendingResponse;
   assert.equal(await unknown.getAttribute('src'),unknownPrevious,'unknown fingerprint blanked before revalidation answered');
   assert.equal(await unknown.evaluate(i=>i.complete&&i.naturalWidth>0),true);
   assert.equal(await page.evaluate(async url=>fetch(url).then(()=>false,()=>true),unknownPrevious),true,'unknown fallback should not keep the retired object URL readable');
   await stillChecking.fulfill({status:404});
   await unknown.waitFor({state:'detached'});
   await page.locator('[data-item-id=card-1] .rs-preview-fallback').getByText('Нет предпросмотра',{exact:true}).waitFor();
   assert.equal(await image.getAttribute('src'),previous,'same painted asset should survive metadata-only change');
   assert.equal(await image.evaluate(i=>i.complete&&i.naturalWidth>0),true);
   assert.equal(await page.evaluate(async url=>fetch(url).then(()=>false,()=>true),previous),true,'obsolete object URL should already be revoked');
   assert.equal(hits.filter(h=>h.phase==='metadata'&&h.id===0).length,0);
   phase='replace';
   const fresh=page.waitForResponse(r=>r.url().endsWith('/thumb/card-0?3')&&r.status()===200);
   await page.evaluate(()=>window.rsPerfFixture.replace(0));
   await fresh;
   await page.waitForFunction(old=>{const img=document.querySelector('[data-item-id=card-0] img');return img?.complete&&img.naturalWidth>0&&img.getAttribute('src')!==old},previous);
   assert.ok(hits.some(h=>h.phase==='replace'&&h.id===0),'same-ID replacement should transfer fresh thumbnail bytes');
  }
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
}
run().catch(error=>{console.error(error);process.exitCode=1;});
