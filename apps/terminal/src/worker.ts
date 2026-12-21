import {MAX_WIRE,validateRequest} from './protocol.ts';
import type {WorkerRequest,WorkerReply} from './protocol.ts';

type SimExports={memory:WebAssembly.Memory;kb_input_ptr:()=>number;kb_input_capacity:()=>number;
 kb_run:(n:number)=>number;kb_output_ptr:()=>number};
const scope=self as unknown as {location:Location;onmessage:(e:MessageEvent<WorkerRequest>)=>void;postMessage:(r:WorkerReply)=>void};
const enc=new TextEncoder(),dec=new TextDecoder('utf-8',{fatal:true});
let boot:Promise<SimExports>|undefined;
async function acquire():Promise<SimExports>{
 const path=new URL('../runtime/philinux_sim.wasm',scope.location.href);
 if(path.origin!==scope.location.origin)throw Error('The simulator asset must stay on the same origin.');
 const response=await fetch(path,{cache:'no-store',credentials:'omit',redirect:'error'});
 if(!response.ok)throw Error('The Rust/WASM simulator asset is not present. Build the verified browser runtime first.');
 const bytes=await response.arrayBuffer();
 const instance=await WebAssembly.instantiate(bytes,{});
 const x=instance.instance.exports;
 if(!(x.memory instanceof WebAssembly.Memory)||typeof x.kb_input_ptr!=='function'||typeof x.kb_input_capacity!=='function'||typeof x.kb_run!=='function'||typeof x.kb_output_ptr!=='function')throw Error('The packaged Rust/WASM runtime does not implement the expected ABI.');
 return x as unknown as SimExports;
}
scope.onmessage=async({data})=>{
 const id=data?.id;
 if(!Number.isSafeInteger(id))return;
 try{
  validateRequest(data.request);
  const ex=await (boot??=acquire());
  const {command,...shape}=data.request;
  const body=enc.encode(JSON.stringify({...shape,...(command===undefined?{}:{line:command})}));
  if(body.length>MAX_WIRE||body.length>ex.kb_input_capacity())throw Error('Request exceeds the simulator wire limit.');
  const start=performance.now(),ip=ex.kb_input_ptr();
  if(ip<0||ip+body.length>ex.memory.buffer.byteLength)throw Error('Simulator request memory refused.');
  new Uint8Array(ex.memory.buffer,ip,body.length).set(body);
  const length=ex.kb_run(body.length),output=ex.kb_output_ptr();
  if(output<=0||length<=0||length>MAX_WIRE||output+length>ex.memory.buffer.byteLength)throw Error('Simulator response memory refused.');
  const value:unknown=JSON.parse(dec.decode(new Uint8Array(ex.memory.buffer,output,length)));
  scope.postMessage({id,ok:true,value,elapsedMs:performance.now()-start,linearMemoryBytes:ex.memory.buffer.byteLength});
 }catch(e){scope.postMessage({id,ok:false,error:e instanceof Error?e.message:'Simulator worker refused the request.'});}
};
