// Test an actual compiled WASM artifact. PHILINUX_ORIGIN points to a local static server.
import assert from 'node:assert/strict';
const origin=process.env.PHILINUX_ORIGIN;
if(!origin||!/^http:\/\/(?:127\.0\.0\.1|localhost):\d+$/.test(origin))throw Error('Set a loopback PHILINUX_ORIGIN.');
const {chromium}=await import(process.env.PLAYWRIGHT_MODULE??'playwright');
const browser=await chromium.launch({headless:true,args:['--no-sandbox'],
 ...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})});
try{
 const page=await browser.newPage({viewport:{width:390,height:844},acceptDownloads:true});
 const requests=[],errors=[];page.on('request',r=>requests.push(r.url()));page.on('pageerror',e=>errors.push(String(e)));
 await page.goto(origin);
 await page.getByRole('heading',{name:'Terminal',exact:true}).waitFor();
 await page.getByRole('button',{name:'Read this panel'}).click();
 await page.getByText('Panel updated from the local Rust/WASM worker.',{exact:true}).waitFor();
 await page.getByLabel('Command',{exact:true}).fill('pwd');
 await page.getByRole('button',{name:'Preview command'}).click();
 await page.getByLabel('Pending plan').waitFor();
 assert.equal(await page.getByLabel('Terminal output').getByLabel('Standard output').count(),0);
 assert.equal(await page.getByRole('button',{name:'Run approved command'}).isDisabled(),true);
 await page.getByRole('checkbox',{name:'I approve this exact simulated command once.'}).check();
 await page.getByRole('button',{name:'Run approved command'}).click();
 const result=page.getByLabel('Terminal output').getByLabel('Standard output');
 await result.waitFor();assert.match((await result.textContent())??'',/^\//);
 await page.getByRole('tab',{name:'Virtual files'}).click();
 await page.getByRole('button',{name:'Read this panel'}).click();
 await page.getByText('Panel updated from the local Rust/WASM worker.',{exact:true}).waitFor();
 const downloadPromise=page.waitForEvent('download');
 await page.getByRole('button',{name:'Export result JSON'}).click();
 const download=await downloadPromise, chunks=[];
 for await(const chunk of await download.createReadStream())chunks.push(chunk);
 const saved=JSON.parse(Buffer.concat(chunks).toString('utf8'));
 assert.equal(saved.class,'SIMULATED');assert.equal(saved.outcome,'COMPLETED');
 await page.getByLabel('Command',{exact:true}).fill('python3');
 await page.getByRole('button',{name:'Preview command'}).click();
 await page.getByText('Core returned a plan that is unavailable for browser execution.',{exact:true}).waitFor();
 assert.equal(await page.getByRole('button',{name:'Run approved command'}).count(),0);
 await page.getByRole('checkbox',{name:'Left-handed layout'}).check();
 assert.equal(await page.locator('main').getAttribute('class'),'left');
 assert.equal(await page.locator('body').evaluate(el=>el.scrollWidth<=innerWidth),true);
 assert.deepEqual(errors,[]);
 assert.ok(requests.every(url=>new URL(url).origin===origin));
 assert.ok(requests.some(url=>url.endsWith('/runtime/philinux_sim.wasm')));
 console.log('PASS: real Chromium, actual packaged Rust WASM simulator, plan-before-run, simulated receipt, native refusal, virtual files, mobile sizing, local assets only.');
}finally{await browser.close()}
