'use strict';
// Run ONLY against a disposable X11 display (xvfb-run). Never use a user's clipboard.
const assert=require('node:assert/strict');
const fs=require('node:fs/promises');
const path=require('node:path');
const crypto=require('node:crypto');
const {execFileSync}=require('node:child_process');
const {fileURLToPath}=require('node:url');
const {_electron}=require('playwright');
const root=path.resolve(__dirname,'..');
function command(exe,args,options={}){
 return execFileSync(exe,args,{timeout:30000,maxBuffer:16*1024*1024,...options});
}
async function run(){
 if(process.platform!=='linux'||process.env.REFSHELF_TEST_X11!=='disposable-xvfb'||!process.env.DISPLAY||process.env.WAYLAND_DISPLAY)
  throw Error('Run only in the CI disposable Xvfb display');
 const packageDir=path.resolve(process.argv[2]||'');
 const appImage=process.argv[3]?await fs.realpath(process.argv[3]):null;
 if(appImage){
   const imageRoot=path.join(root,'.local/p11-linux-appimage');
   assert.ok(appImage.startsWith(imageRoot+path.sep)&&appImage.endsWith('-linux-x64.AppImage'),'Use the AppImage from this checkout');
 }
 const cli=path.join(packageDir,'resources/refshelf');
 const temporary=await fs.mkdtemp(path.join(packageDir,'../linux-smoke-'));
 const library=path.join(temporary,'library'),profile=path.join(temporary,'profile');
 const file=path.join(root,'apps/desktop/assets/refshelf.png');
 const hash=buffer=>crypto.createHash('sha256').update(buffer).digest('hex');
 const before=hash(await fs.readFile(file));
 const parse=(args)=>JSON.parse(command(cli,[...args,'--json'],{encoding:'utf8'}));
 const info=parse(['library','init',library]);
 const imported=parse(['import',library,file]).added[0];
 assert.ok(imported.id);
 const original=path.join(library,imported.own_path);
 assert.equal(hash(await fs.readFile(original)),before);
 // File clipboard round-trip on the synthetic X11 selection; no real user clipboard.
 parse(['clipboard','copy',library,imported.id]);
 const uris=command('/usr/bin/xclip',['-selection','clipboard','-t','text/uri-list','-o'],{encoding:'utf8'}).trim().split(/\r?\n/u);
 assert.equal(uris.length,1);assert.equal(fileURLToPath(uris[0]),original);
 const staging=path.join(temporary,'paste');await fs.mkdir(staging);
 const paste=()=>JSON.parse(command(cli,['exchange-native','paste'],{input:JSON.stringify({directory:staging}),encoding:'utf8'}));
 assert.deepEqual(paste().picks,[{path:original,kind:'file'}]);
 parse(['clipboard','copy',library,'--active-pixels',imported.id]);
 const pixels=command('/usr/bin/xclip',['-selection','clipboard','-t','image/png','-o']);
 assert.ok(pixels.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex')));
 const pixelPick=paste().picks[0];assert.equal(pixelPick.kind,'pixels');
 assert.equal(hash(await fs.readFile(pixelPick.path)),hash(pixels));
 // Real packaged Electron, real Rust subprocess and protocol, no page mock and no sandbox bypass.
 await fs.mkdir(profile);await fs.writeFile(path.join(profile,'last-library.json'),JSON.stringify({directory:library,id:info.library_id}),{mode:0o600});
 const app=await _electron.launch({executablePath:appImage||path.join(packageDir,'RefShelf'),
  args:['--user-data-dir='+profile],cwd:packageDir,env:appImage?{...process.env,APPIMAGE_EXTRACT_AND_RUN:'1'}:process.env,chromiumSandbox:true,timeout:30000});
 try{
  const page=await app.firstWindow();page.setDefaultTimeout(15000);
  await page.waitForURL('refshelf://app/index.html');
  const tile=page.locator('[data-item-id="'+imported.id+'"]');
  await tile.waitFor({state:'visible'});
  await tile.locator('.thumb img').evaluate(img=>img.decode());
  const dimensions=await tile.locator('.thumb img').evaluate(img=>[img.naturalWidth,img.naturalHeight]);
  assert.ok(dimensions.every(n=>n>0&&n<=512));
  const search=page.getByRole('combobox',{name:'Поиск по имени, заметке и тегам'});
  await search.fill('definitely-not-the-fixture');
  await tile.waitFor({state:'detached'});
  await search.fill('refshelf');
  await tile.waitFor({state:'visible'});
  assert.equal(await page.evaluate(()=>typeof window.require),'undefined');
  assert.equal(hash(await fs.readFile(file)),before);
  console.log('Linux X11 '+(appImage?'AppImage extraction-and-run':'portable')+' synthetic clipboard and packaged Electron gallery smoke passed; not a Wayland/Niri acceptance');
 }finally{await app.close();}
}
run().catch(error=>{console.error(error);process.exitCode=1;});
