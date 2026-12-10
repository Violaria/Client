import assert from 'node:assert/strict';
import {build,preview} from 'vite';
import {mkdtemp,rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {chromium} from '@playwright/test';
const directory=await mkdtemp(join(tmpdir(),'armillary-candidates-browser-'));
let browser,server;
try{
 await build({configFile:'web/vite.config.ts',build:{outDir:directory,rollupOptions:{input:resolve('web/test/browser/candidates.html')}},logLevel:'error'});
 server=await preview({configFile:'web/vite.config.ts',build:{outDir:directory},preview:{host:'127.0.0.1',port:0},logLevel:'error'});
 const origin=`http://127.0.0.1:${server.httpServer.address().port}`;
 browser=await chromium.launch({...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{}),headless:true,args:['--no-proxy-server']});
 for(const language of ['en','zh-Hans','la']){
  const context=await browser.newContext(),page=await context.newPage(),external=[],errors=[],choices=[],recoveries=[];
  const attempt=`sampling:${'b'.repeat(64)}:1`,digest='a'.repeat(64);let chosen,policy={kind:'manual'};
  const selection=()=>({sequence:1,attemptId:attempt,resultId:'result',resultDigest:digest,owner:{kind:'run',sessionId:'s',runId:'run'},policy,...(chosen?{candidateId:chosen}:{})});
  page.on('pageerror',e=>errors.push(e.message));
  await page.route('**/*',async route=>{
   const request=route.request(),url=new URL(request.url());
   if(url.origin!==origin){external.push(url.href);return route.abort();}
   if(!url.pathname.startsWith('/api/'))return route.continue();
   assert.equal(request.headers()['armillary-protocol'],'2.0');
   const reply=value=>route.fulfill({status:200,contentType:'application/json',body:JSON.stringify(value)});
   if(request.method()==='GET'&&url.pathname.endsWith('/modelSelections'))return reply(url.searchParams.get('after')==='1'?{items:[]}:{items:[selection()],nextSequence:1});
   if(request.method()==='GET'&&url.pathname.endsWith(encodeURIComponent(attempt)))return reply({selection:selection(),outputTokens:20,candidates:[{id:'first',index:0,blocks:[{kind:'text',text:'<img src="https://untrusted.invalid/image" onerror="window.injected=true">'}]},{id:'second',index:1,blocks:[{kind:'text',text:'Second candidate'},{kind:'toolCall',toolCall:{id:'tool',name:'Exec',arguments:{command:'never-execute-preview'}}}]}]});
   assert.equal(request.method(),'POST');assert.equal(request.headers()['x-csrf-token'],'fixture-csrf');
   if(url.pathname.endsWith(`/${encodeURIComponent(attempt)}/choose`)){
    const value=request.postDataJSON();assert.deepEqual(value,{candidateId:'second',resultDigest:digest});choices.push(value);chosen='second';
    if(choices.length===1)return route.abort('failed');return reply(selection());
   }
   if(url.pathname.endsWith('/runs/run/recoverCandidates')){
    const value={body:request.postDataJSON(),key:request.headers()['idempotency-key']};assert.deepEqual(value.body,{attemptId:attempt,resultDigest:digest});assert(value.key);recoveries.push(value);
    if(recoveries.length===1)return route.abort('failed');return reply({id:'run',sessionId:'s',state:'running',createdAt:'2026-11-10T00:00:00Z'});
   }
   throw Error(`Unexpected request ${request.method()} ${url.pathname}`);
  });
  const base=`${origin}/test/browser/candidates.html?language=${language}`;
  await page.goto(base);await page.locator('[data-candidate-attempt]').waitFor();
  await page.locator('[data-candidate-attempt] button').first().click();
  await page.locator('[data-candidate-id="second"]').waitFor();
  assert.equal(await page.locator('.model-candidates img,.model-candidates script').count(),0);
  assert.equal(await page.evaluate(()=>window.injected),undefined);
  await page.locator('[data-candidate-id="second"] button').click();await page.locator('.model-candidates [role="status"] button').waitFor();
  await page.reload();await page.locator('.model-candidates [role="status"] button').click();await page.waitForFunction(()=>!document.querySelector('.model-candidates [role="status"]'));
  assert.equal(choices.length,2);assert.deepEqual(choices[0],choices[1]);
  await page.locator('.model-candidates > details > .actions button').last().click();await page.waitForFunction(()=>document.querySelectorAll('[data-candidate-attempt]').length===0);
  await page.locator('.model-candidates > details > .actions button').last().click();await page.locator('[data-candidate-attempt]').waitFor();
  await page.goto(`${base}&mode=recover`);await page.locator('[data-candidate-attempt]').waitFor({state:'attached'});if(!await page.locator('.model-candidates > details').evaluate(e=>e.open))await page.locator('.model-candidates > details > summary').click();await page.locator('[data-candidate-attempt] button').last().click();await page.locator('.model-candidates [role="status"] button').waitFor();
  await page.reload();await page.locator('.model-candidates [role="status"] button').click();await page.waitForFunction(()=>!document.querySelector('.model-candidates [role="status"]'));
  assert.equal(recoveries.length,2);assert.deepEqual(recoveries[0],recoveries[1]);
  policy={kind:'index',index:1};chosen=undefined;await page.reload();await page.locator('[data-candidate-attempt] button').first().click();await page.locator('[data-candidate-id="second"]').waitFor();assert.equal(await page.locator('[data-candidate-id] button').count(),0);
  assert.deepEqual(external,[]);assert.deepEqual(errors,[]);if(process.env.ARMILLARY_BROWSER_EVIDENCE)await page.screenshot({path:join(process.env.ARMILLARY_BROWSER_EVIDENCE,`candidate-web-${language}.png`),fullPage:true});await context.close();
  console.log(`${language}: preview inert, explicit choice/recovery survive lost replies and reload, same request/key retained, paging and index policy verified.`);
 }
}finally{await browser?.close();if(server)await new Promise(resolve=>server.httpServer.close(resolve));await rm(directory,{recursive:true,force:true});}
