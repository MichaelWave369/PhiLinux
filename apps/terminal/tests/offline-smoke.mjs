import assert from 'node:assert/strict';
const origin=process.env.PHILINUX_ORIGIN;
if(!origin||!/^http:\/\/(?:127\.0\.0\.1|localhost):\d+$/.test(origin))throw Error('Set a loopback PHILINUX_ORIGIN.');
const {chromium}=await import(process.env.PLAYWRIGHT_MODULE??'playwright');
const browser=await chromium.launch({headless:true,args:['--no-sandbox'],
 ...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})});
try {
 const context=await browser.newContext({viewport:{width:1280,height:800}});
 const page=await context.newPage(), urls=[];
 page.on('request',x=>urls.push(x.url()));
 await page.goto(origin);
 await page.waitForFunction(()=>navigator.serviceWorker.controller!==null);
 await context.setOffline(true);
 await page.reload();
 await page.getByLabel('Command',{exact:true}).fill('echo hello | wc -c');
 await page.getByRole('button',{name:'Preview command'}).click();
 await page.getByRole('checkbox',{name:'I approve this exact simulated command once.'}).check();
 await page.getByRole('button',{name:'Run approved command'}).click();
 const output=page.getByLabel('Terminal output').getByLabel('Standard output');
 await output.waitFor(); assert.match(await output.textContent(),/^6\s*$/);
 assert.ok(urls.every(x=>new URL(x).origin===origin));
 if(process.env.PHILINUX_SCREENSHOT) await page.screenshot({path:process.env.PHILINUX_SCREENSHOT});
 console.log('PASS Chromium desktop offline reload, cached Rust/WASM core, verified simulated pipeline, no off-origin requests.');
} finally { await browser.close(); }
