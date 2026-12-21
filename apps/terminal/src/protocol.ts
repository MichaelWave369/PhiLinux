export type Op='doctor'|'plan'|'run'|'files'|'processes'|'snapshots'|'packages'|'workspaces';
export type Request={op:Op;workspace:string;profile:'default'|'readonly';command?:string;plan?:unknown};
export type Obj=Record<string,unknown>;
export type WorkerRequest={id:number;request:Request};
export type WorkerReply={id:number;ok:boolean;value?:unknown;error?:string;elapsedMs?:number;linearMemoryBytes?:number};
export const MAX_COMMAND=4096;
export const MAX_WIRE=1_048_576;
export const object=(v:unknown):v is Obj=>typeof v==='object'&&v!==null&&!Array.isArray(v);
export function workName(s:string){return /^[a-z0-9](?:[a-z0-9-]{0,31})$/.test(s)}
export function nameClass(value:unknown):string|undefined{
 if(typeof value!=='string')return undefined;
 if(/^(SIMULATED|COMPATIBILITY|EMULATED|NATIVE|GUEST|WASM|UNSUPPORTED|POLICY_DENIED|DENIED|PENDING_AUTHORIZATION)$/i.test(value))return value.toUpperCase();
 return undefined;
}
export function eligiblePlan(plan:unknown){
 if(!object(plan))return false;
 const tags=[plan.mode,plan.class,plan.classification,plan.execution_class].map(nameClass);
 const stages=Array.isArray(plan.stages)?plan.stages:Array.isArray(plan.steps)?plan.steps:[];
 if(/den(?:y|i)|unsupported|blocked|refus|failed/.test(String(plan.status??plan.decision??'').toLowerCase()))return false;
 const eligible=(stage:unknown)=>{
  if(!object(stage)||/den(?:y|i)|unsupported|blocked|refus|failed/.test(String(stage.status??stage.decision??'').toLowerCase()))return false;
  return [stage.mode,stage.class,stage.classification,stage.execution_class].map(nameClass).includes('SIMULATED');
 };
 if(tags.some(t=>t!==undefined&&t!=='SIMULATED'))return false;
 return (tags.includes('SIMULATED')||stages.length>0)&&stages.every(eligible);
}
export function validateRequest(input:Request){
 if(!workName(input.workspace)||!['default','readonly'].includes(input.profile))throw Error('Invalid virtual workspace or profile.');
 if(!['doctor','plan','run','files','processes','snapshots','packages','workspaces'].includes(input.op))throw Error('Unsupported browser operation.');
 if((input.op==='plan'||input.op==='run')&&(typeof input.command!=='string'||!input.command.trim()||input.command.length>MAX_COMMAND))throw Error('Enter a command of at most 4,096 characters.');
 if(input.op==='run'&&(!eligiblePlan(input.plan)||input.profile==='readonly'))throw Error('Browser execution requires a matching simulated plan and writable profile.');
}
