'use strict';
// Browser regression; only a fake bridge and generated notifications.
const {chromium}=require('playwright');
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const out=path.resolve(process.argv[2]||'apps/desktop/dist');
const server=http.createServer(async(req,res)=>{
 try{
  if(req.url!=='/'&&!/^\/assets\/[A-Za-z0-9._-]+$/u.test(req.url)){res.writeHead(404).end();return}
  const file=path.join(out,req.url==='/'?'index.html':req.url.slice(1));
  res.setHeader('content-type',{'.html':'text/html','.js':'text/javascript','.css':'text/css'}[path.extname(file)]||'application/octet-stream');
  res.end(await fs.readFile(file));
 }catch{res.writeHead(404).end()}
});
(async()=>{
 await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
 let browser;
 try{
  browser=await chromium.launch({channel:'msedge',headless:true});
  const page=await browser.newPage({viewport:{width:1440,height:940}});
  page.setDefaultTimeout(5000);
  await page.addInitScript(()=>{
   let revision=1, onRevision;
   const state={writes:[],notifications:Array.from({length:850},(_,i)=>({
    id:'notice-'+i,card_id:null,kind:i%2?'rediscovered':'source_online',path:'fixture',unread:true,created_at:''
   }))};
   window.noticeFixture=state;
   window.refshelf={
    async pickLibrary(){return {id:'fixture',catalog_revision:revision}},
    onConnectionLost(){return ()=>{}},
    onCatalogChanged(fn){onRevision=fn;return ()=>{}},
    async request(method,p={}){
     if(method==='library.info')return {id:'fixture',catalog_revision:revision};
     if(method==='catalog.search')return {total:0,next_page:null,items:[],catalog_revision:revision};
     if(method==='notification.list')return state.notifications.map(n=>({...n}));
     if(method==='notification.read_all'){
      state.writes.push([...p.ids]);
      if(state.writes.length===1)state.notifications.push({id:'new',card_id:null,kind:'source_online',path:'new fixture',unread:true,created_at:''});
      const ids=new Set(p.ids);let affected=0;
      for(const row of state.notifications){if(row.unread&&ids.has(row.id)){affected++;row.unread=false}}
      onRevision({catalog_revision:++revision});
      return {affected};
     }
     return [];
    }
   };
  });
  const button=(name,root=page)=>root.getByRole('button',{name,exact:true});
  await page.goto('http://127.0.0.1:'+server.address().port);
  await button('Открыть библиотеку').click();
  await button('Уведомления 850').click();
  const dialog=page.locator('dialog[open]');
  assert.equal(await dialog.locator('.rs-notice').count(),850);
  await button('Прочитать все',dialog).click();
  await dialog.getByText('new fixture',{exact:true}).waitFor();
  assert.equal(await dialog.locator('.rs-notice').count(),1);
  const first=await page.evaluate(()=>window.noticeFixture.writes);
  assert.equal(first.length,1);
  assert.equal(new Set(first[0]).size,850);
  assert.ok(!first[0].includes('new'));
  await button('Прочитать все',dialog).click();
  await dialog.getByText('Нет непрочитанных уведомлений.').waitFor();
  assert.equal(await button('Прочитать все',dialog).count(),0);
  await page.keyboard.press('Escape');
  await button('Уведомления').waitFor();
  console.log('PASS 850 notifications in one call; later unread row preserved; badge and empty state update');
 }finally{
  await browser?.close();
  await new Promise(resolve=>server.close(resolve));
 }
})().catch(err=>{console.error(err);process.exitCode=1;});
