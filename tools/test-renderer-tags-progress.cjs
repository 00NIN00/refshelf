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
   const page=await browser.newPage({viewport:{width:1440,height:940}});page.setDefaultTimeout(2800);
   try{
    await page.addInitScript(()=>{
     const cards=[{id:'one',name:'Fixture',media_type:'jpeg',state:'missing',byte_size:1,note:'',favorite:false,tags:[],collections:[]}];
     let observe,finish;
     const test={queries:[],imports:[],emit:data=>observe?.(data),emitAt(at,data){
      Object.defineProperty(performance,'now',{configurable:true,value:()=>at});
      try{observe?.(data)}finally{delete performance.now}
     },complete:result=>finish(result)};window.fixture=test;
     window.refshelf={
      onConnectionLost(){return()=>{}},onCatalogChanged(){return()=>{}},onImportProgress(fn){observe=fn;return()=>{observe=null}},
      async pickLibrary(){return {id:'sample-library',catalog_revision:1}},
      async pickImportFiles(){return [{name:'a.jpg',handle:'a',previewUrl:null,media_type:'image'},{name:'b.mp4',handle:'b',previewUrl:null,media_type:'video'}]},async releaseImportFiles(){},
      async request(method,p={}){
       if(method==='library.info')return {id:'sample-library',catalog_revision:1};
       if(method==='catalog.search'){test.queries.push(p.query);return {items:cards,total:1,next_page:null,catalog_revision:1}}
       if(method==='tag.list')return [{id:'school',name:'Школа'},{id:'one',name:'1'}];
       if(method==='item.import'){test.imports.push(p.sources.map(s=>s.handle));return new Promise(resolve=>{finish=resolve})}
       return [];
      }
     };
    });
    await page.goto('http://127.0.0.1:'+server.address().port);
    await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
    await page.locator('[data-item-id=one]').waitFor();await action(page);console.log('PASS '+name);
   }catch(e){failures.push(e);console.error('FAIL '+name+' '+e.message)}
   finally{await page.close()}
  }
  await run('tag rows toggle both signs and preserve signed OR with keyboard',async page=>{
   const open=()=>page.locator('#tags-filter-button').click();
   await open();
   const menu=page.locator('.rs-tag-filter'), school=menu.getByRole('option',{name:/Школа/});
   const state=()=>school.getAttribute('data-tag-sign');
   await school.waitFor();assert.equal(await state(),'none');
   assert.equal(await menu.getByRole('button',{name:'NOT',exact:true}).count(),0);
   await school.getByText('Школа',{exact:true}).click();assert.equal(await state(),'include');
   await school.click();assert.equal(await state(),'none');
   await school.click({button:'right'});assert.equal(await state(),'exclude');
   await school.click({button:'right'});assert.equal(await state(),'none');
   await school.click();await school.click({button:'right'});assert.equal(await state(),'exclude');
   await school.click();assert.equal(await state(),'include');
   const search=menu.getByRole('combobox',{name:'Найти тег',exact:true});
   await search.fill('1');await search.press('ArrowDown');await search.press('Shift+Enter');
   assert.equal(await menu.getByRole('option',{name:/1/}).getAttribute('data-tag-sign'),'exclude');
   await search.press('Control+Alt+o');
   assert.equal(await menu.getByRole('button',{name:'OR',exact:true}).getAttribute('aria-pressed'),'true');
   await page.waitForFunction(()=>window.fixture.queries.some(q=>q.match==='OR'&&q.tag_logic==='signed'&&q.include[0]==='school'&&q.exclude[0]==='one'));
   assert.equal(await menu.count(),1,'live changes must keep the menu open');
   await search.press('Escape');
   const mainSearch=page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам',exact:true});
   await mainSearch.press('Control+Alt+o');
   await page.waitForFunction(()=>window.fixture.queries.some(q=>q.match==='AND'&&q.tag_logic==='signed'&&q.exclude[0]==='one'));
   await open();await menu.getByRole('button',{name:'Очистить выбранные',exact:true}).click();
   assert.equal(await menu.locator('[data-tag-sign]:not([data-tag-sign=none])').count(),0);
   await page.waitForFunction(()=>window.fixture.queries.at(-1)?.include.length===0&&window.fixture.queries.at(-1)?.exclude.length===0);
   await menu.getByRole('combobox',{name:'Найти тег',exact:true}).press('Escape');
   assert.equal(await page.locator('#tags-filter-button').textContent(),'Теги');
  });
  await run('import progress is real, never visually finished before result, and resets on failed-only retry',async page=>{
   await page.getByRole('button',{name:'＋ Импорт',exact:true}).click();
   const dialog=page.locator('dialog[open]');
   await dialog.getByRole('button',{name:'Добавить',exact:true}).click();
   await page.waitForFunction(()=>window.fixture.imports.length===1);
   const p=dialog.getByRole('progressbar',{name:'Обработанные файлы'});
   await p.waitFor();assert.equal(await p.getAttribute('value'),'0');
   const eta=dialog.locator('.rs-progress-eta');
   await eta.getByText('Оцениваем время…',{exact:true}).waitFor();
   const etaBox=await eta.boundingBox();
   await page.evaluate(()=>{
    const sample={phase:'copying',file_index:0,total_files:2,completed_files:0,bytes_total:1024000};
    [[0,0],[500,256000],[1000,512000]].forEach(([at,bytes_done])=>window.fixture.emitAt(at,{...sample,bytes_done}));
   });
   await eta.getByText('До конца этапа: ≈ 5 с',{exact:true}).waitFor();
   const estimatedBox=await eta.boundingBox();
   assert.equal(estimatedBox.height,etaBox.height,'estimate should not change reserved line height');
   await dialog.getByText(/Копируем файл/).waitFor();
   await dialog.getByText(/500\.0 КБ из 1000\.0 КБ/).waitFor();
   const stage=dialog.getByRole('progressbar',{name:'Текущий этап'});
   assert.equal(await stage.getAttribute('max'),'1024000');
   assert.equal(await stage.getAttribute('value'),'512000');
   await page.evaluate(()=>window.fixture.emit({phase:'validating',file_index:1,total_files:2,completed_files:1}));
   await dialog.getByText(/1 из 2/).waitFor();assert.equal(await p.getAttribute('value'),'1');
   assert.equal(await dialog.getByText(/500\.0 КБ из 1000\.0 КБ/).count(),0);
   assert.equal(await stage.count(),0);
   await eta.getByText('Оцениваем время…',{exact:true}).waitFor();
   await page.evaluate(()=>window.fixture.emit({phase:'finished',file_index:1,total_files:2,completed_files:2}));
   await dialog.getByText(/Завершаем импорт/).waitFor();assert.notEqual(await p.getAttribute('value'),'2');
   assert.equal(await eta.textContent(),'','settling must not retain an ETA');
   await page.evaluate(()=>window.fixture.complete({added:[{id:'one'}],promoted:[],duplicate:[],failed:[{index:1,handle:'b',message:'fixture error'}]}));
   await dialog.getByText(/fixture error/).waitFor();assert.equal(await p.count(),0);assert.equal(await eta.count(),0);
   await dialog.getByRole('button',{name:'Повторить неудачные',exact:true}).click();
   await page.waitForFunction(()=>window.fixture.imports.length===2);
   assert.deepEqual(await page.evaluate(()=>window.fixture.imports),[['a','b'],['b']]);
   await page.evaluate(()=>window.fixture.emit({phase:'hashing',file_index:0,total_files:1,completed_files:0}));
   await dialog.getByText(/Проверяем содержимое/).waitFor();
   await eta.getByText('Оцениваем время…',{exact:true}).waitFor();
   await dialog.getByText('b.mp4',{exact:true}).last().waitFor();
   await page.evaluate(()=>window.fixture.complete({added:[{id:'new'}],promoted:[],duplicate:[],failed:[]}));
   await dialog.waitFor({state:'hidden'});await page.locator('.toast').getByText(/Импортировано.*2/).waitFor();
  });
  if(failures.length)throw Error(failures.length+' tag/progress case(s) failed');
 }finally{await browser?.close();await new Promise(r=>server.close(r))}
})().catch(e=>{console.error(e.message);process.exitCode=1;});
