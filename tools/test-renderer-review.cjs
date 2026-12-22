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
  async function run(name,action){
   if(process.env.RS_RENDERER_CASE&&!name.includes(process.env.RS_RENDERER_CASE))return;
   const page=await browser.newPage({viewport:{width:1440,height:940}});page.setDefaultTimeout(2800);
   try{
    await page.addInitScript(()=>{
     const cards=Array.from({length:3},(_,i)=>({id:'i'+i,name:'Fixture '+i,media_type:'jpeg',state:i===1?'missing':'available',byte_size:1,note:'',favorite:false,tags:[],collections:[]}));
     let onChanged,rev=1;
     const test={mode:'success',picks:[{name:'a.jpg',handle:'a',previewUrl:null,media_type:'image'}],imports:[],libraryChoices:0,originalRequests:[],editing:false,readStarted:false};window.fixture=test;
     window.refshelf={
      onConnectionLost(){return()=>{}},onCatalogChanged(fn){onChanged=fn;return()=>{}},
      async pickLibrary(){test.libraryChoices++;return {id:'sample-library',catalog_revision:rev}},
      async openOriginal(params){test.originalRequests.push(structuredClone(params));return {cancelled:params.action==='custom'}},async pickImportFiles(){return test.picks},async releaseImportFiles(){},
      async pasteMedia(){return {picks:test.picks,failed:[],warning:'Файл из внешней программы проверен не полностью'}},
      async request(method,p={}){
       if(method==='library.info')return {id:'sample-library',catalog_revision:rev};
       if(method==='catalog.search')return {items:cards.filter(i=>!p.query.text||i.name.includes(p.query.text)),total:cards.length,next_page:null,catalog_revision:rev};
       if(method==='notification.list')return [{id:'n1',card_id:'i0',kind:'rediscovered',path:'x',unread:!test.readDone,created_at:''}];
       if(method==='notification.read'){test.readStarted=true;await new Promise(r=>setTimeout(r,350));test.readDone=true;return {read:'n1'}}
       if(method==='item.info')return cards.find(c=>c.id===p.id);
       if(method==='item.edit'){test.editing=true;await new Promise(r=>setTimeout(r,380));const c=cards.find(i=>i.id===p.id);c.favorite=p.favorite;test.editing=false;const n=++rev;setTimeout(()=>onChanged?.({catalog_revision:n}),0);return {...c}}
       if(method==='item.import'){
        test.imports.push(p.sources.map(s=>s.handle));
        if(test.mode==='partial')return {added:[],promoted:[],duplicate:[{id:'i0',index:0}],failed:[{index:1,handle:'b',code:'unsupported_media',message:'QuickTime (MOV) is not supported. Export the video as MP4; changing the file extension is not enough.'}]};
        return {added:p.sources.map(()=>({id:'new'})),promoted:[],duplicate:[],failed:[]};
       }
       return [];
      }
     };
    });
    await page.goto('http://127.0.0.1:'+server.address().port);
    await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
    await page.locator('[data-item-id=i0]').waitFor();await action(page);console.log('PASS '+name);
   }catch(e){failures.push(e);console.error('FAIL '+name+' '+e.message)}
   finally{await page.close()}
  }
  await run('view menu stays inside viewport and aligned with its control without inspector',async page=>{
   const trigger=page.getByRole('button',{name:'Вид сетки',exact:true});
   const icon=page.getByRole('button',{name:'Свойства файла',exact:true});
   async function bounds(){const br=await trigger.boundingBox(),box=await page.locator('.popover').boundingBox();assert.ok(box.x>=7&&box.x+box.width<=1440-7,'popover clips viewport');assert.ok(Math.abs((br.x+br.width)-(box.x+box.width))<=11,'popover right edge did not track trigger')}
   await trigger.click();await bounds();await page.keyboard.press('Escape');
   await icon.click();assert.equal(await page.locator('.shell.no-inspector').count(),1);
   await trigger.click();await bounds();
   assert.equal(await page.getByRole('button',{name:'Плитки',exact:true}).getAttribute('aria-pressed'),'true');
   await page.getByRole('button',{name:'По пропорциям',exact:true}).click();
   assert.equal(await page.getByRole('button',{name:'По пропорциям',exact:true}).getAttribute('aria-pressed'),'true');
  });
  await run('only safe dialogs close on the backdrop; busy notification and trash/import stay open',async page=>{
   const dlg=page.locator('dialog[open]');
   await page.getByRole('button',{name:'Управление тегами',exact:true}).click();await dlg.waitFor();
   await page.mouse.click(15,15);assert.equal(await dlg.count(),0,'tag manager stayed open');
   await page.getByRole('button',{name:/Уведомления/}).click();await dlg.waitFor();
   await page.getByRole('button',{name:'Отметить прочитанным',exact:true}).click();await page.waitForFunction(()=>window.fixture.readStarted);
   await page.mouse.click(15,15);assert.equal(await dlg.count(),1,'busy notification closed');
   await page.getByText('Нет непрочитанных уведомлений.').waitFor();
   await page.mouse.click(15,15);assert.equal(await dlg.count(),0,'idle notification stayed open');
   await page.locator('[data-item-id=i1]').click();await page.keyboard.press('Delete');await dlg.waitFor();await page.mouse.click(15,15);assert.equal(await dlg.count(),1,'trash confirmation closed');
   await page.keyboard.press('Escape');await page.getByRole('button',{name:'＋ Импорт',exact:true}).click();await dlg.waitFor();
   await page.mouse.click(15,15);assert.equal(await dlg.count(),1,'active import draft closed on backdrop');
  });
  await run('clean import closes with count; warning and duplicate/MOV report persists and resumes',async page=>{
   const dlg=page.locator('dialog[open]');
   await page.getByRole('button',{name:'＋ Импорт',exact:true}).click();await dlg.getByRole('button',{name:'Добавить',exact:true}).click();
   await dlg.waitFor({state:'hidden'});await page.locator('.toast').getByText(/Импортировано.*1/).waitFor();
   await page.locator('[data-item-id=i0]').focus();await page.keyboard.press('Control+v');await dlg.waitFor();
   await dlg.getByRole('button',{name:'Добавить',exact:true}).click();
   await dlg.locator('.rs-import-summary').waitFor();await dlg.getByText('Файл из внешней программы проверен не полностью',{exact:true}).waitFor();await page.keyboard.press('Escape');
   await page.evaluate(()=>{window.fixture.mode='partial';window.fixture.picks.push({name:'renamed.mp4',handle:'b',previewUrl:null,media_type:'video'})});
   await page.getByRole('button',{name:'＋ Импорт',exact:true}).click();await dlg.getByRole('button',{name:'Добавить',exact:true}).click();
   await dlg.getByText(/QuickTime \(MOV\).*недостаточно/).waitFor();await dlg.getByRole('button',{name:'К карточке',exact:true}).click();
   await dlg.waitFor({state:'hidden'});
   await page.getByRole('button',{name:'К результатам импорта',exact:true}).click();await dlg.waitFor();
   await dlg.getByText(/QuickTime \(MOV\).*недостаточно/).waitFor();
   await page.evaluate(()=>window.fixture.mode='success');
   await dlg.getByRole('button',{name:'Повторить неудачные',exact:true}).click();
   await dlg.getByText(/файл уже есть/).waitFor();assert.deepEqual(await page.evaluate(()=>window.fixture.imports.at(-1)),['b']);
  });
  await run('sidebar library action is visually steady and guarded through favorite write',async page=>{
   const button=page.getByRole('button',{name:'Открыть другую библиотеку',exact:true});
   const initial=await button.evaluate(el=>({opacity:getComputedStyle(el).opacity,color:getComputedStyle(el).color,y:el.getBoundingClientRect().y}));
   await page.locator('[data-item-id=i1]').click();await page.keyboard.press('f');await page.waitForFunction(()=>window.fixture.editing);
   const during=await button.evaluate(el=>({opacity:getComputedStyle(el).opacity,color:getComputedStyle(el).color,y:el.getBoundingClientRect().y}));
   assert.deepEqual(during,initial,'bottom-left button dims or moves during favorite');
   await button.evaluate(el=>el.click());assert.equal(await page.evaluate(()=>window.fixture.libraryChoices),1);
   await page.waitForFunction(()=>!window.fixture.editing);
  });
  await run('original context actions use only the clicked card ID and action',async page=>{
   const menu=page.locator('.popover.rs-item-menu');
   const original=(action)=>menu.locator('[data-rs-open-original='+action+']');
   const card=(id)=>page.locator('[data-item-id='+id+']');
   const calls=()=>page.evaluate(()=>window.fixture.originalRequests);
   const actions=['reveal','default','custom'];
   await card('i1').click({button:'right'});
   for(const action of actions)assert.equal(await original(action).isDisabled(),true);
   await page.keyboard.press('Escape');
   await card('i0').click({button:'right'});
   await menu.waitFor();
   for(const action of actions)assert.equal(await original(action).getAttribute('data-rs-open-id'),'i0');
   await page.keyboard.press('Escape');
   await menu.waitFor({state:'hidden'});
   assert.deepEqual(await calls(),[],'Closing menu must not request an original');
   await card('i0').click();
   await card('i2').click({button:'right'});
   const custom=original('custom');
   assert.equal(await custom.innerText(),'Открыть с помощью…');
   assert.equal(await custom.getAttribute('data-rs-open-id'),'i2');
   await custom.click(); // Fake picker returns cancelled, without performing any external action.
   await menu.waitFor({state:'hidden'});
   assert.deepEqual(await calls(),[{id:'i2',action:'custom'}]);
   assert.equal(await page.locator('.toast').count(),0,'Cancel must not show launch success or try another action');
   await card('i0').click({button:'right'});
   assert.equal(await original('reveal').innerText(),'Показать в Проводнике');
   await original('reveal').click();
   await page.getByText('Команда открытия Проводника отправлена',{exact:true}).waitFor();
   await card('i2').click({button:'right'});
   assert.equal(await original('default').innerText(),'Открыть в приложении по умолчанию');
   await original('default').click();
   await page.getByText('Команда открытия файла отправлена',{exact:true}).waitFor();
   assert.deepEqual(await calls(),[{id:'i2',action:'custom'},{id:'i0',action:'reveal'},{id:'i2',action:'default'}],
    'Exactly one opaque request for each concrete click; no paths or alternative launch');
  });
  if(failures.length)throw Error(failures.length+' review case(s) failed');
 }finally{await browser?.close();await new Promise(r=>server.close(r))}
})().catch(e=>{console.error(e.message);process.exitCode=1;});
