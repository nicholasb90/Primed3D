// CPU reference for the same 100 sphere queries as examples/bench.rs.
// Exclude DOM updates and texture uploads. Compare face counts, not frame rates.
const fs=require("node:fs"),vm=require("node:vm");
const src = require("./web-reference.cjs");
function cut(a,b){return src.slice(src.indexOf(a),src.indexOf(b,src.indexOf(a)+1))}
const env={S:{brushR:2},DataView,Float32Array,Set,Map,count:0};
env.mf=()=>env.count++;
vm.createContext(env);
vm.runInContext(cut("function pB(","function pA(")+cut("function buildAdj(","$('fi').addEventListener")+cut("function bSph(","function fillF("),env);
let t=performance.now();
const b=fs.readFileSync(process.argv[2]);
const {p,n}=env.pB(b.buffer.slice(b.byteOffset,b.byteOffset+b.length));
env.buildAdj(p,n);
console.log("load + adjacency ms",performance.now()-t);
env.S.geo={getAttribute:()=>({array:p})};env.S.fc={length:n*3};
const times=[];
for(let j=0;j<100;j++){
 const index=(Math.floor(j*n/100)+16384)%n;
 const [x,y,z]=[0,1,2].map(k=>{const i=index*9+k;return Math.fround(Math.fround(Math.fround(p[i]+p[i+3])+p[i+6])/3)});
 t=performance.now();env.bSph({x,y,z});times.push(performance.now()-t);
}
times.sort((a,b)=>a-b);
console.log("hits",env.count,"p50 ms",times[49],"p95 ms",times[94],"peak RSS KiB",process.resourceUsage().maxRSS);