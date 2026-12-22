'use strict';
// Run against a Vite-built desktop renderer with Playwright available.
// Only local fixture data; no real library, clipboard, or native media.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const assets=/^\/assets\/[A-Za-z0-9._-]+$/u;
const mime={'.html':'text/html','.js':'text/javascript','.css':'text/css'};
const server=http.createServer(async(req,res)=>{
 try{
  if(req.url!=='/'&&!assets.test(req.url)){res.writeHead(404).end();return;}
  const file=path.join(out,req.url==='/'?'index.html':req.url.slice(1));
  res.setHeader('content-type',mime[path.extname(file)]||'application/octet-stream');
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404).end();}
});

async function run(){
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:1440,height:940}});
  page.setDefaultTimeout(5000);
  await page.addInitScript(()=>{
   let rev=1, notify, settlePending;
   const cards=['ok','retry','pending'].map(id=>({
    id,name:'Fixture '+id,media_type:'png',state:'available',byte_size:123,note:'',favorite:false,tags:[],collections:[],
    own_path:'media/'+id+'.png',fingerprint:'asset-first-'+id,
   }));
   const image='data:image/svg+xml,'+encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="72" height="48"><rect width="100%" height="100%" fill="green"/></svg>');
   const trace={requests:[],searches:[],finishPending:()=>settlePending?.(),metadata(){
    cards[0].favorite=true;cards[0].note='Changed fixture note';cards[0].tags=['fixture-tag'];
    notify?.({catalog_revision:++rev});
   },replace(){
    cards[0].fingerprint='asset-replaced-ok';notify?.({catalog_revision:++rev});
   }};
   window.thumbFixture=trace;
   window.refshelf={
    async pickLibrary(){return {id:'fixture',catalog_revision:rev};},
    onConnectionLost(){return ()=>{};},
    onCatalogChanged(fn){notify=fn;return ()=>{notify=null;};},
    async request(method,p={}){
     if(method==='library.info')return {id:'fixture',catalog_revision:rev};
     if(method==='catalog.search'){
      const matching=p.query?.text?cards.filter(card=>card.id.includes(p.query.text)):cards;
      trace.searches.push(rev);return {total:matching.length,next_page:null,items:matching.map(card=>({...card})),catalog_revision:rev};
     }
     if(method==='item.thumbnail'){
      const revision=rev;trace.requests.push({id:p.id,revision});
     if(p.id==='pending'&&revision===1)await new Promise(resolve=>{settlePending=resolve;});
      return {url:(p.id==='retry'&&revision===1?'data:image/png;base64,broken':image)+'#r'+revision,media_type:'image'};
     }
     return [];
    },
   };
  });
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  const ok=page.locator('[data-item-id=ok] .thumb'),retry=page.locator('[data-item-id=retry] .thumb');
  await ok.locator('img').evaluate(img=>img.decode());
  await page.waitForFunction(()=>window.thumbFixture.requests.length===3);
  await retry.locator('.rs-preview-fallback').waitFor();
  const initial=await ok.locator('img').getAttribute('src');
  await page.evaluate(()=>{
   const image=document.querySelector('[data-item-id=ok] .thumb img');
   window.thumbFixture.originalNode=image;
   window.thumbFixture.metadata();
  });
  await page.waitForFunction(()=>document.querySelector('[data-item-id=retry] img')?.src.includes('#r2'));
  await retry.locator('img').evaluate(img=>img.decode());
  await page.waitForFunction(()=>document.querySelector('[data-item-id=pending] img')?.src.includes('#r2'));
  await page.evaluate(()=>window.thumbFixture.finishPending());
  const during=await page.evaluate(()=>({
   sameNode:window.thumbFixture.originalNode===document.querySelector('[data-item-id=ok] .thumb img'),
   requests:window.thumbFixture.requests.filter(x=>x.revision===2).map(x=>x.id).sort(),
  }));
  assert.equal(during.sameNode,true);
  assert.equal(await ok.locator('img').getAttribute('src'),initial,'metadata-only revision replaced the painted src');
  assert.deepEqual(during.requests,['pending','retry'],'only failed or unfinished thumbnails should retry');
  const search=page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам'});
  await search.fill('retry');
  await ok.waitFor({state:'detached'});
  await search.fill('');
  await page.waitForFunction(()=>document.querySelector('[data-item-id=ok] img')?.src.includes('#r2'));
  await ok.locator('img').evaluate(img=>img.decode());
  await page.evaluate(()=>window.thumbFixture.replace());
  await page.waitForFunction(()=>document.querySelector('[data-item-id=ok] img')?.src.includes('#r3'));
  await ok.locator('img').evaluate(img=>img.decode());
  assert.equal((await retry.locator('img').getAttribute('src')).endsWith('#r2'),true,'unrelated thumbnail changed on source replacement');
  assert.equal((await page.locator('[data-item-id=pending] img').getAttribute('src')).endsWith('#r2'),true,'late obsolete reply replaced a newer thumbnail');
  const requests=await page.evaluate(()=>window.thumbFixture.requests.map(x=>x.revision+':'+x.id).sort());
  assert.deepEqual(requests,['1:ok','1:pending','1:retry','2:ok','2:pending','2:retry','3:ok']);
  console.log('PASS painted thumbnail: 0 requests on metadata-only revision; failed, pending and hidden thumbnails retry; only the replaced source reloads');
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
}
run().catch(error=>{console.error(error);process.exitCode=1;});
