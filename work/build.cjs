const fs = require('node:fs');
const path = require('node:path');
const root = __dirname;
const assets = {};
for (const name of fs.readdirSync(path.join(root, 'assets'))) {
  const ext = path.extname(name);
  if (!['.jpg', '.gif', '.mp4'].includes(ext)) continue;
  const data = fs.readFileSync(path.join(root,'assets',name));
  if (!data.length) throw new Error('Empty asset '+name);
  const type = {'.jpg':'image/jpeg','.gif':'image/gif','.mp4':'video/mp4'}[ext];
  assets[path.basename(name,ext)] = `data:${type};base64,${data.toString('base64')}`;
}
if (Object.keys(assets).length !== 18) throw new Error(`Expected 18 assets, found ${Object.keys(assets).length}`);
const source = fs.readFileSync(path.join(root,'prototype.html'),'utf8');
const meta=JSON.parse(fs.readFileSync(path.join(root,'asset-metadata.json'),'utf8'));
const credits=JSON.parse(fs.readFileSync(path.join(root,'credits.json'),'utf8'));
const html = source.replace('/*ASSET_DATA*/{}',JSON.stringify(assets)).replace('/*ASSET_METADATA*/{}',JSON.stringify(meta)).replace('/*MEDIA_CREDITS*/[]',JSON.stringify(credits).replaceAll('<','\\u003c'));
new (require('node:vm').Script)(html.match(/<script>([\s\S]+)<\/script>/)[1]);
fs.writeFileSync(path.join(root,'..','outputs','index.html'),html);
console.log(`Built standalone HTML: ${Math.round(Buffer.byteLength(html)/1024)} KB, ${Object.keys(assets).length} embedded media`);
