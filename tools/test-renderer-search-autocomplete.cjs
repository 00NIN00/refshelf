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
     const cards=[{id:'one',name:'Fixture one',media_type:'jpeg',state:'missing',byte_size:1,note:'',favorite:false,tags:[],collections:[]}];
     cards.push(...Array.from({length:12},(_,i)=>({...cards[0],id:'other'+i,name:'Fixture '+i})));
     let createTag;
     window.fixture={queries:[],createPending:false,finishCreate:()=>createTag({id:'newly-created',name:'Новый тег'})};
     window.refshelf={
      onConnectionLost(){return()=>{}},onCatalogChanged(){return()=>{}},
      async pickLibrary(){return {id:'sample-library',catalog_revision:1}},
      async prepareMediaDrag(){return {token:'mock',failed:[]}},
      async request(method,p={}){
       if(method==='library.info')return {id:'sample-library',catalog_revision:1};
       if(method==='catalog.search'){window.fixture.queries.push(p.query);return {items:cards,total:cards.length,next_page:null,catalog_revision:1}}
       if(method==='tag.create'){window.fixture.createPending=true;return new Promise(resolve=>{createTag=resolve})}
       if(method==='tag.list')return ['1','2','3'].map(id=>({id,name:id}));
       return [];
      }
     };
    });
    await page.goto('http://127.0.0.1:'+server.address().port);
    await page.getByRole('button',{name:'Открыть библиотеку',exact:true}).click();
    await page.locator('[data-item-id=one]').waitFor();
    await action(page);console.log('PASS '+name);
   }catch(e){failures.push(e);console.error('FAIL '+name+' '+e.message)}
   finally{await page.close()}
  }
  const mainSearch=page=>page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам',exact:true});
  const suggestions=page=>page.getByRole('listbox',{name:'Подсказки тегов',exact:true});
  async function open(page){
   await mainSearch(page).click();await suggestions(page).waitFor();
  }
  async function closed(page){
   assert.equal(await suggestions(page).count(),0,'search suggestions remained open');
   assert.equal(await mainSearch(page).getAttribute('aria-expanded'),'false');
  }
  await run('reset never opens autocomplete on empty search, including when first visible',async page=>{
   const reset=page.getByRole('button',{name:'Сбросить',exact:true});
   const include=async()=>{await open(page);await suggestions(page).getByRole('option',{name:'Включить тег 1',exact:true}).click();await closed(page)};
   await include();await reset.click();await closed(page);
   assert.equal(await mainSearch(page).inputValue(),'');
   // The popup overlays this chip-bar control at this viewport. Exercise its action while open
   // directly, without dismissing it beforehand through the separate outside-focus guard.
   await include();await open(page);await reset.evaluate(el=>el.click());await closed(page);
   await mainSearch(page).focus();await closed(page);
   await open(page);assert.equal(await suggestions(page).getByRole('option').count(),3);
  });
  await run('search field X clears text without reopening suggestions',async page=>{
   const search=mainSearch(page),clear=page.getByRole('button',{name:'Очистить поиск',exact:true});
   await search.fill('Fixture');await suggestions(page).waitFor();
   await clear.click();await closed(page);
   assert.equal(await search.inputValue(),'');
   assert.equal(await search.evaluate(el=>el===document.activeElement),true);
   await search.fill('Fixture');await search.press('Escape');
   await clear.click();await closed(page);await open(page);
  });
  await run('empty search dismisses on gallery/sidebar/note pointer, including retained focus',async page=>{
   const card=page.locator('[data-item-id=other9]');
   await open(page);await card.click();await closed(page);
   assert.equal(await card.getAttribute('aria-selected'),'true');
   // A gallery pointer can preserve the input focus (for example if its mousedown default is cancelled).
   await open(page);
   await card.evaluate(el=>el.addEventListener('mousedown',e=>e.preventDefault(),{once:true}));
   await card.click();assert.equal(await mainSearch(page).evaluate(el=>el===document.activeElement),true);await closed(page);
   await open(page);
   const note=page.getByRole('textbox',{name:'Заметка',exact:true});
   await note.click();await closed(page);await note.fill('private synthetic note');
   assert.equal(await note.evaluate(el=>el===document.activeElement),true);
   await closed(page);
   await open(page);await page.getByRole('button',{name:'Управление тегами',exact:true}).click();await closed(page);
   await page.keyboard.press('Escape');
  });
  await run('suggestions remain inside the composite, Escape and focus leaving dismiss',async page=>{
   await open(page);
   await page.keyboard.press('Tab');assert.equal(await suggestions(page).count(),1);
   await page.keyboard.press('Escape');await closed(page);
   await open(page);
   let inside=true;
   for(let i=0;i<8;i++){
    await page.keyboard.press('Tab');
    inside=await page.evaluate(()=>!!document.activeElement?.closest('.search'));
    if(!inside)break;
    assert.equal(await suggestions(page).count(),1);
   }
   assert.equal(inside,false);await closed(page);
   await open(page);await mainSearch(page).blur();await closed(page);
  });
  await run('explicit click and keyboard selections, query text and operator still work',async page=>{
   await open(page);
   await suggestions(page).getByRole('option',{name:'Включить тег 2',exact:true}).click();await closed(page);
   await page.waitForFunction(()=>window.fixture.queries.at(-1)?.include.includes('2'));
   const search=mainSearch(page);
   // Arrow navigation opens closed suggestions without forcing a mouse click.
   await search.press('ArrowDown');await suggestions(page).waitFor();
   await search.press('Shift+Enter');await closed(page);
   await page.waitForFunction(()=>window.fixture.queries.at(-1)?.exclude.includes('1'));
   await search.press('ArrowDown');await search.press('Enter');await closed(page);
   await page.waitForFunction(()=>window.fixture.queries.at(-1)?.include.includes('1')&&!window.fixture.queries.at(-1)?.exclude.includes('1'));
   await search.press('Control+Alt+o');
   await page.waitForFunction(()=>window.fixture.queries.at(-1)?.match==='OR');
   await search.fill('Fixture');await suggestions(page).waitFor();await page.locator('[data-item-id=one]').click();await closed(page);
   assert.equal(await search.inputValue(),'Fixture');
   await page.waitForFunction(()=>window.fixture.queries.at(-1)?.text==='Fixture');
  });
  await run('completing an async tag suggestion never steals focus from another input',async page=>{
   await mainSearch(page).fill('Новый тег');
   await suggestions(page).getByRole('option',{name:'Создать тег Новый тег',exact:true}).click();
   await page.waitForFunction(()=>window.fixture.createPending);
   // Applying the completed tag changes the query and can remove a card inspector;
   // the independent Tags search stays mounted and lets us verify focus ownership.
   await page.locator('#tags-filter-button').click();
   const other=page.getByRole('combobox',{name:'Найти тег',exact:true});await other.waitFor();
   await closed(page);await page.evaluate(()=>window.fixture.finishCreate());
   await page.waitForFunction(()=>window.fixture.queries.at(-1)?.include.includes('newly-created'));
   assert.equal(await other.evaluate(el=>el===document.activeElement),true);
   await closed(page);
  });
  if(failures.length)throw Error(failures.length+' search-composite case(s) failed');
 }finally{await browser?.close();await new Promise(r=>server.close(r))}
})().catch(e=>{console.error(e.message);process.exitCode=1;});
