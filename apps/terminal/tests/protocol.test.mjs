import {test} from 'node:test';
import assert from 'node:assert/strict';
import {eligiblePlan,nameClass,validateRequest,workName} from '../src/protocol.ts';
const plan={class:'SIMULATED',stages:[{class:'SIMULATED'}]};
test('only matching browser simulator plan and all simulated pipeline stages',()=>{
 assert.ok(eligiblePlan(plan));
 for(const value of [null,{}, {class:'NATIVE'}, {class:'NATIVE',stages:[{class:'SIMULATED'}]}, {class:'SIMULATED',status:'DENIED'}, {class:'SIMULATED',stages:[{class:'WASM'}]}, {stages:[{class:'UNSUPPORTED'}]}])assert.equal(eligiblePlan(value),false);
 assert.equal(nameClass('WASM'),'WASM');assert.equal(nameClass('fabricated Linux guest'),undefined);
});
test('local wire validation refuses invalid contexts, missing consent bridge and non-browser classes',()=>{
 const x={op:'run',workspace:'default',profile:'default',command:'pwd',plan};
 assert.doesNotThrow(()=>validateRequest(x));
 for(const v of [{workspace:'../home'}, {profile:'readonly'}, {op:'native'}, {command:''}, {command:'x'.repeat(4097)}, {plan:null}])assert.throws(()=>validateRequest({...x,...v}));
 assert.ok(workName('unit-test'));assert.equal(workName('starts with spaces'),false);
});
