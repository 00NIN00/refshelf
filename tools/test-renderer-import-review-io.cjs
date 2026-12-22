'use strict';
const {chromium}=require('playwright'),fs=require('node:fs/promises'),http=require('node:http'),path=require('node:path'),assert=require('node:assert/strict');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const png=Buffer.from('R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7','base64');
(async()=>{
 const loads=[];
 const server=http.createServer(async(req,res)=>{
  const match=/^\/review\/(\d+)\.gif$/.exec(req.url);
  if(match){loads.push(Number(match[1]));res.writeHead(200,{'Content-Type':'image/gif','Cache-Control':'no-store'});res.end(png);return;}
  try{
   const file=path.join(out,req.url==='/'?'index.html':req.url);
   res.setHeader('content-type',{'.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'text/html');
   res.end(await fs.readFile(file));
  }catch{res.writeHead(404).end();}
 });
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:1440,height:940},reducedMotion:'reduce'});page.setDefaultTimeout(4500);
  await page.addInitScript(()=>{
   let complete;
   const control={began:false,done:()=>complete({added:[{id:'one'}],promoted:[],duplicate:[],failed:[]})};
   window.reviewIO=control;
   window.refshelf={
    async pickLibrary(){return {id:'sample-library',catalog_revision:1}},onConnectionLost(){return()=>{}},onCatalogChanged(){return()=>{}},
    async pickImportFiles(){return Array.from({length:24},(_,i)=>({name:'fixture-'+i+'.gif',handle:'h'+i,previewUrl:'/review/'+i+'.gif',media_type:'gif'}))},
    async releaseImportFiles(){},onImportProgress(){return()=>{}},
    async request(method){
     if(method==='library.info')return {id:'sample-library',catalog_revision:1};
     if(method==='catalog.search')return {items:[],total:0,next_page:null,catalog_revision:1};
     if(method==='item.import'){control.began=true;return new Promise(resolve=>{complete=resolve})}
     return [];
    }
   };
  });
  await page.goto('http://127.0.0.1:'+server.address().port);
  await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
  await page.getByRole('button',{name:'＋ Импорт',exact:true}).click();
  const review=page.locator('dialog[open] .import-files');
  await review.locator('img[alt="fixture-0.gif"]').waitFor();
  await page.waitForFunction(()=>document.querySelector('img[alt="fixture-0.gif"]')?.naturalWidth===1);
  await page.waitForTimeout(100);
  const initially=[...new Set(loads)];
  assert.ok(initially.length>=1&&initially.length<=5,'first look should open only visible rows, actual '+initially.length);
  assert.ok(!loads.includes(23),'offscreen original must remain unopened');
  await review.evaluate(e=>{e.scrollTop=e.scrollHeight});
  await page.waitForFunction(()=>document.querySelector('img[alt="fixture-23.gif"]')?.naturalWidth===1);
  assert.ok(loads.includes(23),'scrolling preserves preview for the last row');
  assert.equal(await review.locator('img[alt="fixture-0.gif"]').count(),0,'previously visible rows no longer load');
  await page.getByRole('button',{name:'Добавить',exact:true}).click();
  await page.waitForFunction(()=>window.reviewIO.began);
  const before=loads.length;await review.evaluate(e=>{e.scrollTop=0});
  await page.waitForTimeout(150);
  assert.equal(loads.length,before,'no new preview requests during active import');
  assert.equal(await review.locator('img,video').count(),0,'active transfer holds stable rows without opening media');
  await page.evaluate(()=>window.reviewIO.done());await review.waitFor({state:'hidden'});
  console.log(JSON.stringify({passed:true,initialPreviewRequests:initially.length,candidateCount:24,scrolledPreviewRequests:before,activeImportPreviewRequests:loads.length-before}));
 }finally{await browser?.close();await new Promise(resolve=>server.close(resolve));}
})().catch(error=>{console.error(error);process.exitCode=1;});
