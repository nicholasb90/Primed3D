// Run the unmodified HTML's geometry + exporter functions without the browser UI.
const fs = require('node:fs'), vm = require('node:vm');
const html = require('./web-reference.cjs');
const cut=(a,b)=>html.slice(html.indexOf(a),html.indexOf(b,html.indexOf(a)+a.length));
const out='target/reference';
fs.mkdirSync(out,{recursive:true});
const mode=process.argv[2]||'cmy', height=Number(process.argv[3]||1);
const points=[[0,0,0],[1,0,0],[0,1,0],[0,0,height]];
const faces=[[0,2,1],[0,1,3],[1,2,3],[2,0,3]];
const colors=[[31,0,0],[0,31,0],[0,0,31],[16,10,24]];
const buf=Buffer.alloc(84+50*faces.length);
buf.writeUInt32LE(faces.length,80);
faces.forEach((face,i)=>{
 face.flatMap(j=>points[j]).forEach((v,j)=>buf.writeFloatLE(v,96+i*50+j*4));
 const [r,g,b]=colors[i]; buf.writeUInt16LE(32768+r*1024+g*32+b,132+i*50);
});
fs.writeFileSync(out+'/colour.stl',buf);
const S={fn:'colour',mesh:true,filHex:{c:'#00FFFF',m:'#FF00FF',y:'#FFFF00',k:'#000000',w:'#FFFFFF'},fil2A:'#ffffff',fil2B:'#000000'};
const env={S,console,TextEncoder,Uint8Array,DataView,ArrayBuffer,sl:async()=>{},$:id=>({classList:{add(){},remove(){}},style:{},value:id==='fmode'?mode:'0'}),THREE:{Color:class {constructor(hex){[this.r,this.g,this.b]=hex.match(/../g).map(x=>parseInt(x,16)/255);this.r=this.g=this.b=hex==='#ffffff'?1:0}}}};
vm.createContext(env);
vm.runInContext(cut('function pB(','function pA(')+cut('function cTZ(','// ── Filament Colour')+cut('async function processModel()', 'function dl3MF(')+cut('function makeZip(','</script>'),env);
const d=env.pB(buf.buffer);S.fc=d.colors;S.geo={getAttribute:()=>({array:d.p})};
if(mode==='solid'){
 const web=fs.readFileSync('0.9.8.84.50.html','utf8');
 const extract=(a,b)=>{
  const i=web.indexOf(a), j=web.indexOf(b,i+a.length);
  if(i===-1||j===-1) throw new Error('Solid export reference changed');
  return web.slice(i,j);
 };
 S.compressExport=false;
 Object.assign(env,{Blob,stopProcTips(){}});
 vm.runInContext(
  extract('async function makeZipC(','function makeZip(')+
  extract('function crc32(data)','// .primed3d Save / Load')+
  `async function processModel(){
    const mode='solid',pos=S.geo.getAttribute('position').array,nf=S.fc.length/3;
    const ov=$('po'),te=$('pt'),fe=$('pf');
    ${extract('  // ── SOLID COLOURS EXPORT','\n  let zMn=Infinity,zMx=-Infinity;')}
  }`,env);
}
const start=performance.now();
env.processModel().then(async ()=>{
 const bytes=mode==='solid'?await S.mdl3mf.arrayBuffer():S.mdl3mf;
 fs.writeFileSync(out+'/'+mode+'.3mf',Buffer.from(bytes));
 console.log(mode,height,Math.round(performance.now()-start),'ms',process.resourceUsage().maxRSS,'KiB peak RSS');
});
