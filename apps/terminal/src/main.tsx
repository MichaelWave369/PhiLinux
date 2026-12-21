import {useEffect,useRef,useState} from 'react';
import type {FormEvent,KeyboardEvent,ReactNode} from 'react';
import {createRoot} from 'react-dom/client';
import {eligiblePlan,MAX_COMMAND,nameClass,object,validateRequest,workName} from './protocol.ts';
import type {Request,WorkerReply} from './protocol.ts';
import './style.css';

const controls=[['doctor','Capability status'],['files','Virtual files'],['processes','Process panel'],['snapshots','Snapshot timeline'],['packages','Package registry'],['workspaces','Workspace list']] as const;
type Panel=typeof controls[number][0];
type Log={command:string;result:unknown;stats?:{elapsedMs?:number;linearMemoryBytes?:number}};
type Pending={shape:Request;plan:unknown;token:number};
const label=(s:string)=>s.replace(/[_-]/g,' ').replace(/^./,c=>c.toUpperCase());
function Data({value,depth=0}:{value:unknown;depth?:number}):ReactNode{
 if(value===undefined||value===null)return <span className="quiet">Not supplied</span>;
 if(typeof value==='string'||typeof value==='number'||typeof value==='boolean')return String(value);
 if(depth>6)return <span className="quiet">See JSON export for nested evidence.</span>;
 if(Array.isArray(value))return value.length?<ol>{value.slice(0,100).map((v,i)=><li key={i}><Data value={v} depth={depth+1}/></li>)}</ol>:<span className="quiet">None reported</span>;
 if(object(value))return <dl>{Object.entries(value).slice(0,100).map(([k,v])=><div key={k}><dt>{label(k)}</dt><dd><Data value={v} depth={depth+1}/></dd></div>)}</dl>;
 return <span className="quiet">Unsupported value</span>
}
const cls=(v:unknown)=>object(v)?[v.class,v.mode,v.classification,v.execution_class,v.backend,v.route].map(nameClass).find(Boolean):undefined;
function Classes({value}:{value:unknown}){
 const mode=cls(value);
 const stages=object(value)?(Array.isArray(value.stages)?value.stages:Array.isArray(value.steps)?value.steps:[]):[];
 return <><span className={mode==='SIMULATED'?'chip simulated':'chip'}>{mode??'NO CLASS REPORTED'}</span>
 {stages.length>0&&<ol className="stages" aria-label="Pipeline stage classes">{stages.map((s,i)=><li key={i}>Stage {i+1} <span className={cls(s)==='SIMULATED'?'chip simulated':'chip'}>{cls(s)??'NO CLASS REPORTED'}</span></li>)}</ol>}</>
}
function responseBox(value:unknown){
 if(!object(value))return {outcome:undefined,verification:undefined,stdout:undefined,stderr:undefined};
 return {outcome:value.outcome,verification:value.verification,stdout:value.stdout,stderr:value.stderr}
}
function isRefusal(value:unknown){
 return object(value)&&[value.status,value.outcome,value.decision,value.class].some(v=>typeof v==='string'&&/refus|denied|unavailable|unsupported/i.test(v));
}
function App(){
 const [command,setCommand]=useState('');
 const [workspace,setWorkspace]=useState('default');
 const [profile,setProfile]=useState<Request['profile']>('default');
 const [left,setLeft]=useState(false);
 const [pending,setPending]=useState<Pending>();
 const [consented,setConsented]=useState(false);
 const [logs,setLogs]=useState<Log[]>([]);
 const [history,setHistory]=useState<string[]>([]);
 const [cursor,setCursor]=useState(-1);
 const [panel,setPanel]=useState<Panel>('doctor');
 const [panels,setPanels]=useState<Partial<Record<Panel,unknown>>>({});
 const [last,setLast]=useState<Log>();
 const [error,setError]=useState('');
 const [status,setStatus]=useState('No runtime result yet.');
 const [busy,setBusy]=useState(false);
 const boot=useRef<Worker|undefined>(undefined);
 const inFlight=useRef<{id:number;timeout:number;finish:(r:WorkerReply)=>void}|undefined>(undefined);
 const serial=useRef(0);
 const planSerial=useRef(0);
 const tabRefs=useRef<(HTMLButtonElement|null)[]>([]);
 const terminal=useRef<HTMLInputElement|null>(null);
 function complete(value:WorkerReply){
  const active=inFlight.current;
  if(!active||active.id!==value.id)return;
  inFlight.current=undefined;window.clearTimeout(active.timeout);
  setBusy(false);active.finish(value);
 }
 function worker(){
  if(boot.current)return boot.current;
  const w=new Worker(new URL('./worker.ts',import.meta.url),{type:'module'});
  w.addEventListener('message',(event:MessageEvent<WorkerReply>)=>complete(event.data));
  w.addEventListener('error',()=>{
   const active=inFlight.current;
   if(active)complete({id:active.id,ok:false,error:'The local worker stopped. No successful result was recorded.'});
   w.terminate();if(boot.current===w)boot.current=undefined;
  });
  boot.current=w;
  return w;
 }
 useEffect(()=>()=>{if(inFlight.current)window.clearTimeout(inFlight.current.timeout);boot.current?.terminate()},[]);
 function ask(request:Request,finish:(r:WorkerReply)=>void){
  if(inFlight.current)return;
  setError('');
  try{validateRequest(request)}catch(e){setError(e instanceof Error?e.message:'Invalid request.');return}
  let w:Worker;
  try{w=worker()}catch{setError('A local Web Worker could not start in this browser.');return}
  const id=++serial.current;
  const timeout=window.setTimeout(()=>{
   w.terminate();
   if(boot.current===w)boot.current=undefined;
   setPending(undefined);setConsented(false);
   complete({id,ok:false,error:'Local deadline reached. Worker was terminated; unpersisted virtual state may be lost. No automatic retry.'});
  },15_000);
  inFlight.current={id,finish,timeout};setBusy(true);setStatus('Waiting for the local Rust/WASM worker.');
  w.postMessage({id,request});
 }
 function clearPlan(){setPending(undefined);setConsented(false);setError('');setStatus('Inputs changed. Preview again.')}
 function preview(e:FormEvent){
  e.preventDefault();
  const shape:Request={op:'plan',command,workspace,profile};
  ask(shape,r=>{
   if(!r.ok){setError(r.error??'Preview unavailable.');setStatus('No execution occurred.');return;}
   const plan=object(r.value)&&object(r.value.plan)?r.value.plan:r.value;
   setPending({shape,plan,token:++planSerial.current});setConsented(false);
   setStatus(eligiblePlan(plan)&&profile!=='readonly'?'Plan received. Nothing ran; approval is separate.':'Core returned a plan that is unavailable for browser execution.');
  })
 }
 function run(){
  const p=pending;
  if(!p||!consented||p.shape.command!==command||p.shape.workspace!==workspace||p.shape.profile!==profile||!eligiblePlan(p.plan))return;
  setPending(undefined);setConsented(false);
  ask({...p.shape,op:'run',plan:p.plan},r=>{
   if(!r.ok){setError(r.error??'Execution unavailable.');setStatus('No completed result was recorded.');return}
   const entry={command,result:r.value,stats:{elapsedMs:r.elapsedMs,linearMemoryBytes:r.linearMemoryBytes}};
   setLogs(old=>[...old,entry].slice(-40));setLast(entry);setHistory(old=>[...old,command].slice(-50));setCursor(-1);
   setStatus(isRefusal(r.value)?'The local simulator returned a refusal.':'Local worker returned execution evidence. Inspect its outcome and execution class.');
  });
 }
 function refresh(current:Panel){
  ask({op:current,workspace,profile},r=>{
   if(!r.ok){setError(r.error??'Panel unavailable.');setStatus('No backend evidence received.');return}
   setPanels(old=>({...old,[current]:r.value}));
   setStatus(isRefusal(r.value)?'This panel is not available in the local runtime.':'Panel updated from the local Rust/WASM worker.');
  })
 }
 function key(e:KeyboardEvent<HTMLInputElement>){
  if(!history.length||!['ArrowUp','ArrowDown'].includes(e.key))return;
  e.preventDefault();const next=e.key==='ArrowUp'?Math.min(history.length-1,cursor+1):Math.max(-1,cursor-1);
  setCursor(next);setCommand(next<0?'':history[history.length-1-next]);clearPlan();
 }
 function keyPanel(e:KeyboardEvent<HTMLButtonElement>,i:number){
  const next=e.key==='ArrowRight'?(i+1)%controls.length:e.key==='ArrowLeft'?(i+controls.length-1)%controls.length:e.key==='Home'?0:e.key==='End'?controls.length-1:-1;
  if(next<0)return;e.preventDefault();setPanel(controls[next][0]);tabRefs.current[next]?.focus();
 }
 function save(){
  if(!last||last.result===undefined)return;
  const blob=URL.createObjectURL(new Blob([JSON.stringify(last.result,null,2)+'\n'],{type:'application/json'}));
  const a=document.createElement('a');a.href=blob;a.download='philinux-simulator-receipt.json';a.click();window.setTimeout(()=>URL.revokeObjectURL(blob),30_000)
 }
 const panelValue=panels[panel];
 const currentPlan=pending?.plan;
 const supports=eligiblePlan(currentPlan)&&profile!=='readonly';
 return <main className={left?'left':''}>
  <header><p className="eyebrow">PHI369 LABS · LOCAL TERMINAL</p><h1>ΦLinux <span>KernelBridge</span></h1><p>Inspect the plan, then run in a bounded virtual Linux workspace.</p></header>
  <aside><strong>Browser scope: simulator only.</strong> A Rust core compiled to WASM is a delivery mechanism, not a Linux kernel or a sandboxed native program. Host processes, networks, and guests are unavailable from this page.</aside>
  <div className="bar">
   <label>Virtual workspace<input value={workspace} disabled={busy} onChange={e=>{setWorkspace(e.target.value);clearPlan();setPanels({})}} maxLength={32} spellCheck={false} aria-invalid={!workName(workspace)}/></label>
   <label>Preview profile<select value={profile} disabled={busy} onChange={e=>{setProfile(e.target.value as Request['profile']);clearPlan();setPanels({})}}><option value="default">Simulator</option><option value="readonly">Preview only</option></select></label>
   <label className="flip"><input type="checkbox" checked={left} onChange={e=>setLeft(e.target.checked)}/> Left-handed layout</label>
  </div>
  <div className="grid">
   <section className="console" aria-labelledby="terminal"><h2 id="terminal">Terminal</h2>
    <form onSubmit={preview} className="command"><label>Command <input ref={terminal} value={command} maxLength={MAX_COMMAND} required disabled={busy} spellCheck={false} autoComplete="off" onKeyDown={key} onChange={e=>{setCommand(e.target.value);setCursor(-1);clearPlan()}} placeholder="pwd"/></label>
     <button type="submit" disabled={busy||!command.trim()}>Preview command</button></form>
    <p className="quiet">Use ↑ and ↓ for this session’s submitted command history.</p>
    <p role="status" aria-live="polite">{status}</p>{error&&<p role="alert">{error}</p>}
    {pending&&<div className="plan" aria-label="Pending plan" key={pending.token}><h3>Plan preview</h3><Classes value={currentPlan}/><Data value={currentPlan}/>
     {supports&&<><label className="flip"><input type="checkbox" checked={consented} onChange={e=>setConsented(e.target.checked)}/> I approve this exact simulated command once.</label>
      <button type="button" disabled={!consented||busy} onClick={run}>Run approved command</button></>}
     <button type="button" onClick={()=>{clearPlan();terminal.current?.focus()}}>Discard preview</button></div>}
    <div role="log" aria-label="Terminal output" aria-live="polite">
     {!logs.length?<p className="quiet">No execution output in this session.</p>:logs.map((line,i)=>{
      const r=responseBox(line.result);
      return <article key={i}><h3><code>$ {line.command}</code></h3><Classes value={line.result}/>
       <p>{String(r.outcome??'No outcome supplied')} · {String(r.verification??'No verification label supplied')}</p>
       {typeof r.stdout==='string'&&r.stdout&&<pre aria-label="Standard output">{r.stdout}</pre>}
       {typeof r.stderr==='string'&&r.stderr&&<pre aria-label="Standard error">{r.stderr}</pre>}
      </article>})}
    </div>
   </section>
   <section className="cockpit" aria-labelledby="cockpit"><h2 id="cockpit">Virtual workspace cockpit</h2>
    <div className="tabs" role="tablist" aria-label="Workspace evidence panels">{controls.map(([which,title],i)=><button ref={el=>{tabRefs.current[i]=el}} key={which} id={'tab-'+which}
    role="tab" type="button" aria-selected={panel===which} aria-controls="panel-body" tabIndex={panel===which?0:-1} onKeyDown={e=>keyPanel(e,i)} onClick={()=>setPanel(which)}>{title}</button>)}</div>
    <div id="panel-body" role="tabpanel" aria-labelledby={'tab-'+panel}><h3>{controls.find(([which])=>which===panel)?.[1]}</h3>
    <button type="button" disabled={busy||!workName(workspace)} onClick={()=>refresh(panel)}>Read this panel</button>
    {panelValue===undefined?<p>No data loaded. Unsupported panels remain unavailable.</p>:<><Classes value={panelValue}/><Data value={panelValue}/></>}</div>
   </section>
  </div>
  <section aria-labelledby="resources"><h2 id="resources">Resource and receipt evidence</h2>
   {last?.stats?<dl><div><dt>Observed worker compute elapsed</dt><dd>{last.stats.elapsedMs?.toFixed(2)??'Unavailable'} ms</dd></div>
   <div><dt>WASM linear memory buffer</dt><dd>{last.stats.linearMemoryBytes??'Unavailable'} bytes</dd></div></dl>:<p>No executed request measurements.</p>}
   <p className="quiet">Browser wall time and WASM allocation capacity, not operating-system resource enforcement, physical RSS, GPU memory, or guest metrics.</p>
   <button type="button" disabled={!last} onClick={save}>Export result JSON</button>
   {last&&<details><summary>Inspect last receipt</summary><Data value={last.result}/></details>}
  </section>
  <footer>ΦLinux · Research candidate. External tool contracts are not live integrations.</footer>
 </main>
}
createRoot(document.getElementById('root')!).render(<App/>);
