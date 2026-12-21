import {readFile,writeFile,mkdir,readdir,copyFile} from 'node:fs/promises';
import {createHash} from 'node:crypto';
import {resolve} from 'node:path';
const dist=resolve('apps/terminal/dist');
const wasm=resolve(process.env.PHILINUX_WASM??'target/wasm32-unknown-unknown/release/philinux.wasm');
await mkdir(dist+'/runtime',{recursive:true}); await copyFile(wasm,dist+'/runtime/philinux_sim.wasm');
const assets=(await readdir(dist+'/assets')).sort().map(f=>'./assets/'+f);
const pins=['./','./index.html',...assets,'./runtime/philinux_sim.wasm','./offline-register.js'];
if(!assets.length) throw Error('run the pinned frontend build first');
const template=await readFile(dist+'/index.html','utf8');
if(!template.includes('offline-register.js')) throw Error('offline registration missing');
const sum=createHash('sha256');for(const p of pins.slice(1,-1))sum.update(await readFile(resolve(dist,p)));
const cache='philinux-'+sum.digest('hex').slice(0,24);
await writeFile(dist+'/offline-register.js',"if ('serviceWorker' in navigator) navigator.serviceWorker.register('./offline-sw.js').catch(console.error);\n");
await writeFile(dist+'/offline-sw.js',`
const NAME=${JSON.stringify(cache)}, FILES=${JSON.stringify(pins)};
const scope=new URL(self.registration.scope);
const owned=new Set(FILES.map(path=>new URL(path,scope).href));
self.addEventListener('install',e=>e.waitUntil(caches.open(NAME).then(c=>c.addAll(FILES)).then(()=>self.skipWaiting())));
self.addEventListener('activate',e=>e.waitUntil(self.clients.claim()));
self.addEventListener('fetch',e=>{
 const req=e.request;
 if(req.method!=='GET'||!owned.has(req.url))return;
 e.respondWith(caches.open(NAME).then(async c=>(await c.match(req))??fetch(req)));
});
`);
console.log(`Prepared local shell + WASM and exact offline precache (${pins.length} paths).`);
