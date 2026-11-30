const http=require('node:http');
const fs=require('node:fs');
const path=require('node:path');
const file=path.join(__dirname,'..','outputs','index.html');
function createPreviewServer(){return http.createServer((req,res)=>{
 if(req.url!=='/'&&req.url!=='/index.html'){res.writeHead(404);res.end('Not found');return}
 const stream=fs.createReadStream(file);
 stream.on('error',()=>{if(!res.headersSent)res.writeHead(503);res.end('Build the prototype first: npm run build')});
 stream.on('open',()=>{res.writeHead(200,{'Content-Type':'text/html; charset=utf-8','Cache-Control':'no-store'});stream.pipe(res)});
})}
module.exports={createPreviewServer};
if(require.main===module)createPreviewServer().listen(4173,'127.0.0.1',()=>console.log('Local preview: http://127.0.0.1:4173'));
