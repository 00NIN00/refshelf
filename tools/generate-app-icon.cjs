// Original RefShelf app mark. Rebuild the checked-in assets with Node only.
'use strict';
const fs=require('node:fs'), path=require('node:path'), {deflateSync}=require('node:zlib');
const dir=path.resolve(__dirname,'../apps/desktop/assets');
const background=[31,36,33], sage=[178,206,173], ink=[48,65,52], cream=[227,237,221];
function rect(x,y,l,t,r,b,rad){
  const u=x-Math.max(l+rad,Math.min(x,r-rad)),v=y-Math.max(t+rad,Math.min(y,b-rad));
  return u*u+v*v<=rad*rad;
}
function sample(x,y){
  if(!rect(x,y,2,2,62,62,13)) return null;
  if(rect(x,y,12,47,52,51,2))return cream;
  if(rect(x,y,15,14,49,43,4)){
    if((x-39)**2+(y-22)**2<=9)return cream;
    if(x>=19&&x<=45&&y<=39&&y>=Math.min(26+Math.abs(x-27)*1.04,30+Math.abs(x-38)*.84))return ink;
    return sage;
  }
  return background;
}
function rgba(n){const data=Buffer.alloc(n*n*4);for(let y=0;y<n;y++)for(let x=0;x<n;x++){
 const s=[0,0,0];let hits=0;for(let j=0;j<4;j++)for(let i=0;i<4;i++){const c=sample((x+(i+.5)/4)*64/n,(y+(j+.5)/4)*64/n);if(c){hits++;for(let k=0;k<3;k++)s[k]+=c[k]}}
 const off=(y*n+x)*4;for(let k=0;k<3;k++)data[off+k]=hits?Math.round(s[k]/hits):0;data[off+3]=Math.round(255*hits/16);
}return data;}
const crcTable=Array.from({length:256},(_,i)=>{let c=i;for(let j=0;j<8;j++)c=c&1?0xedb88320^(c>>>1):c>>>1;return c>>>0;});
function chunk(type,payload){const b=Buffer.alloc(payload.length+12);b.writeUInt32BE(payload.length);b.write(type,4);payload.copy(b,8);let crc=0xffffffff;
 for(const v of b.subarray(4,b.length-4))crc=crcTable[(crc^v)&255]^(crc>>>8);b.writeUInt32BE((crc^0xffffffff)>>>0,b.length-4);return b;}
function png(n){const d=rgba(n),scan=Buffer.alloc(n*(1+n*4)),head=Buffer.alloc(13);head.writeUInt32BE(n);head.writeUInt32BE(n,4);head[8]=8;head[9]=6;
 for(let y=0;y<n;y++)d.copy(scan,y*(n*4+1)+1,y*n*4,(y+1)*n*4);
 return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',head),chunk('IDAT',deflateSync(scan,{level:9})),chunk('IEND',Buffer.alloc(0))]);}
const sizes=[16,24,32,48,64,128,256],imgs=sizes.map(png),hdr=Buffer.alloc(6+16*sizes.length);
hdr.writeUInt16LE(1,2);hdr.writeUInt16LE(sizes.length,4);let off=hdr.length;
for(let i=0;i<sizes.length;i++){const k=6+16*i;hdr[k]=hdr[k+1]=sizes[i]%256;hdr.writeUInt16LE(1,k+4);hdr.writeUInt16LE(32,k+6);hdr.writeUInt32LE(imgs[i].length,k+8);hdr.writeUInt32LE(off,k+12);off+=imgs[i].length;}
fs.writeFileSync(path.join(dir,'refshelf.ico'),Buffer.concat([hdr,...imgs]));
fs.writeFileSync(path.join(dir,'refshelf.png'),imgs.at(-1));
