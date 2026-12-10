import { chooseConfig, pick, editCode } from './sessionBrowser.mjs';
import assert from 'node:assert/strict';
import {build,preview} from 'vite';
import {mkdtemp,rm,readFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {chromium,expect} from '@playwright/test';
import {route as apiRoute} from '../web/src/routes.ts';
const source=JSON.parse(await readFile('vendor/armillaryRuntime/crates/drivers/catalogs/tabularium.json','utf8'));
const ids=Object.keys(source.apis),revision='tabulariumBf1caa2@1';
const drivers=ids.map(id=>({id,version:'1',protocol:'native',capabilities:['chat'],remoteCancellation:false,instanceParametersSchema:{type:'object'},modelParametersSchema:{type:'object',additionalProperties:true},modelRecipes:{version:'1',profiles:id==='vLLM'?['agent','candidates']:['agent'],catalog:{id,revision,parameters:source.apis[id].parameters,source:source.source}}}));
const aliasKey=id=>Object.keys(source.apis[id].parameters).find(k=>source.apis[id].parameters[k].kind==='number');
const aliases=id=>({[aliasKey(id)]:source.apis[id].parameters[aliasKey(id)].initial});
const instance=(id,i)=>({id:`instance-${i}`,revision:1,driver:id,endpoint:'http://localhost:8000',resourceGroup:'gpu',maxConcurrency:1,parameters:{contextMeter:'utf8Estimate'},modelDefaults:{parameters:{default_future:false},catalogRevision:'older',aliases:aliases(id)}});
const binding=(id,i)=>({id:`brain-${i}`,revision:1,instance:{id:`instance-${i}`,revision:1},providerModel:'custom-model',contextTokens:32768,maxOutputTokens:256,capabilities:['chat'],parameters:{future:{nullable:null,on:false,n:0,empty:[]}},recipe:{version:'1',profile:'agent',catalogRevision:'older',aliases:aliases(id),requestOptions:{headers:{'X-Account':{secretRef:'private/account',prefix:'Bearer '}},query:[{name:'mode',value:{value:'a'}},{name:'mode',value:{value:'b'}}]}}});
const directory=await mkdtemp(join(tmpdir(),'armillary-model-editor-browser-'));
let browser,server;
try{
 await build({configFile:'web/vite.config.ts',build:{outDir:directory,rollupOptions:{input:resolve('web/test/browser/model-editor.html')}},logLevel:'error'});
 server=await preview({configFile:'web/vite.config.ts',build:{outDir:directory},preview:{host:'127.0.0.1',port:0},logLevel:'error'});
 const origin=`http://127.0.0.1:${server.httpServer.address().port}`;
 browser=await chromium.launch({...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{}),headless:true,args:['--no-sandbox']});
 for(const language of ['en','zh-Hans','la']){
  const context=await browser.newContext({viewport:{width:language==='la'?430:1300,height:1000}}),page=await context.newPage(),errors=[],external=[],posts=[];
  const configs={instances:ids.map(instance),bindings:ids.map(binding)},accepted=new Map();let lose=false,readable=true;
  page.on('pageerror',e=>errors.push(e.message));
  await page.route('**/*',async route=>{
   const request=route.request(),url=new URL(request.url());if(url.origin!==origin){external.push(request.url());return route.abort();}if(!url.pathname.startsWith('/api/'))return route.continue();
   const send=(value,status=200)=>route.fulfill({status,contentType:'application/json',body:JSON.stringify(value)});
   if(url.pathname===apiRoute('listDrivers').path)return send({items:drivers});
   const parts=url.pathname.split('/'),kind=parts[4];
   if(parts[3]==='config'){
    if(request.method()==='POST'){
     assert.equal(request.headers()['x-csrf-token'],'fixture-csrf');assert.equal(request.headers()['if-match'],'1');
     const body=request.postDataJSON();posts.push(structuredClone(body));accepted.set(`${kind}/${body.id}/${body.revision}`,body);
     if(lose){lose=false;return route.abort();}return send(body);
    }
    if(parts.length===5)return send(configs[kind]??[]);
    const body=accepted.get(`${kind}/${parts[5]}/${parts[6]}`);return body&&readable?send(body):send({error:{code:'config.missing',class:'notFound',message:'not available',params:{},requestId:'fixture',retryable:false}},404);
   }
   throw Error(`Unexpected ${request.method()} ${url.pathname}`);
  });
  const url=`${origin}/test/browser/model-editor.html?language=${language}`;
  await page.goto(url);const field=path=>page.locator(`[data-field="${path}"]`);
  const kinds=page.locator('.config-navigation > label .select-trigger');
  await pick(page,kinds,'bindings');
  for(let i=0;i<ids.length;i++){
   const alias=aliasKey(ids[i]),initial=String(source.apis[ids[i]].parameters[alias].initial);
   await chooseConfig(page,`brain-${i} · 1`);
   await expect(page.locator('.driver-strip')).toContainText(ids[i]);
   await expect(page.locator('.driver-strip .banner')).toHaveCount(0);
   // Aliases saved against an older catalog stay as written; editing them records the current catalog.
   await expect(field(`recipe/aliases/${alias}`).locator('textarea')).toHaveValue(initial);
   await editCode(field(`recipe/aliases/${alias}`),'9');
   await expect(field(`recipe/aliases/${alias}`).locator('input')).toHaveValue('9');
   const native={future:{nullable:null,on:false,n:0,empty:[],object:{}},temperature:0};
   await editCode(field('parameters'),JSON.stringify(native));
   if(i===0){
    await field(`recipe/aliases/${alias}`).locator('input').fill('-');await page.reload();await expect(field(`recipe/aliases/${alias}`).locator('input')).toHaveValue('-');await expect(page.locator('.config-editor .primary')).toBeDisabled();await field(`recipe/aliases/${alias}`).locator('input').fill('9');
    await pick(page,field('recipe/profile').locator('.select-trigger'),{label:'candidates'});
    await page.locator('.config-optional-tray [data-property="recipe/candidateSelection"]').click();await editCode(field('recipe/candidateSelection'),'{"kind":"manual"}');
   }
   await page.locator('.config-mode button').nth(1).click();const value=JSON.parse(await page.locator('.config-raw').inputValue());assert.deepEqual(value.parameters,native);assert.equal(value.recipe.aliases[alias],9);assert.equal(value.recipe.catalogRevision,revision);
   assert.deepEqual(value.recipe.requestOptions,binding(ids[i],i).recipe.requestOptions);
   await page.locator('.config-mode button').first().click();
   if(i===0){
    // Publication accepted, reply and readback lost. Reload checks the saved immutable revision.
    lose=true;readable=false;await page.locator('.config-editor .primary').click();await page.locator('.config-editor .banner').waitFor();await page.reload();readable=true;await page.locator('.config-editor .banner button').first().click();
   }else await page.locator('.config-editor .primary').click();
   await expect.poll(()=>JSON.stringify(posts.at(-1))).toBe(JSON.stringify(value));
  }
  assert.equal(posts.length,7);
  // Switching the explicit instance preserves existing fields and never repins aliases.
  await chooseConfig(page);await pick(page,field('instance').locator('.select-trigger'),JSON.stringify({id:'instance-1',revision:1}));await expect(page.locator('.driver-strip')).toContainText(ids[1]);await page.locator('.config-mode button').nth(1).click();assert.equal(JSON.parse(await page.locator('.config-raw').inputValue()).parameters.temperature,0);await page.locator('.config-mode button').first().click();
  await pick(page,kinds,'instances');await chooseConfig(page);await editCode(field('modelDefaults/parameters'),'{"default_future":false,"unknown":null}');await page.locator('.config-mode button').nth(1).click();assert.deepEqual(JSON.parse(await page.locator('.config-raw').inputValue()).modelDefaults.parameters,{default_future:false,unknown:null});await page.locator('.config-mode button').first().click();
  assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
  if(process.env.ARMILLARY_BROWSER_EVIDENCE)await page.screenshot({path:join(process.env.ARMILLARY_BROWSER_EVIDENCE,`model-editor-${language}.png`),fullPage:true});
  console.log(`${language}: all seven catalogs, catalog pin on edit, advisory range, native JSON, request options, reload, lost publication, instance switch, defaults and offline resources passed.`);await context.close();
 }
}finally{await browser?.close();if(server)await new Promise(resolve=>server.httpServer.close(resolve));await rm(directory,{recursive:true,force:true});}
