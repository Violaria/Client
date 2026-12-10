import { openModule, chooseSession, inspectSession, chooseConfig, pick } from './sessionBrowser.mjs';
import {chromium,expect} from '@playwright/test';
import {readFileSync,writeFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
import {translator} from '../web/src/l10n.ts';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.CAP_TEST_URL,token=readFileSync(process.env.CAP_TEST_TOKEN,'utf8').trim(),evidence=process.env.CAP_TEST_EVIDENCE;
async function response(path,method='GET',body){return fetch(url+path,{method,headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0",...(body?{'Content-Type':'application/json'}:{}),...(path.endsWith('/runs')?{'Idempotency-Key':crypto.randomUUID()}:{})},body:body?JSON.stringify(body):undefined});}
async function api(path,method='GET',body){const r=await response(path,method,body);assert(r.ok,await r.clone().text());return r.json();}
async function until(get,predicate){for(let i=0;i<200;i++){const value=await get();if(predicate(value))return value;await new Promise(r=>setTimeout(r,100));}throw Error('Workflow wait timed out');}
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{for(const language of ['en','zh-Hans','la']){
 const t=translator(language),sid=(await api(apiRoute('createSession').path,'POST',{recipe:{id:'waits',revision:1},workspaceId:'work'})).id;
 const context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:1000}}),page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',e=>errors.push(e.message));await context.route('**/*',r=>{const u=new URL(r.request().url());if(['http:','https:'].includes(u.protocol)&&u.origin!==url){external.push(u.origin);return r.abort();}return r.continue();});
 await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,sid);await page.locator('#message').waitFor();
 await api(apiRoute('createRun',{sessionId:sid}).path,'POST',{input:'Launch main workflow once.'});await expect(page.locator('.conversation .decision-bank .approval')).toHaveCount(1);await page.locator('.conversation .decision-bank .approval button.primary').click();
 const jobs=await until(()=>api(apiRoute('listJobs',{sessionId:sid}).path),v=>v.items.length&&v.items[0].state==='waiting'),jid=jobs.items[0].id;
 await until(()=>api(apiRoute('sessionSnapshot',{sessionId:sid}).path),v=>v.runs.some(r=>r.state==='completed'));
 const snapshot=await api(apiRoute('sessionSnapshot',{sessionId:sid}).path);await page.locator('#message').fill('unsent 草稿 ē');
 await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:jid.slice(0,8)}).click();
 const wait=page.locator('.workflow-wait[aria-label="child/gate"]');await expect(wait.locator('form')).toHaveCount(1);
 const request={stepPath:'child/gate',signal:'continue',idempotencyKey:crypto.randomUUID(),payload:{answer:language,marker:'browser-wait'}};
 await wait.locator('input').fill(request.idempotencyKey);await wait.locator('textarea').fill('{invalid');await wait.locator('button').click();await expect(wait.locator('textarea')).toHaveValue('{invalid');
 await page.waitForTimeout(300);assert.equal((await api(apiRoute('getJob',{sessionId:sid,jobId:jid}).path)).workflowWaits[0].state,'waiting');
 await wait.locator('textarea').fill(JSON.stringify(request.payload));await page.waitForTimeout(1200);await expect(wait.locator('input')).toHaveValue(request.idempotencyKey);await expect(wait.locator('textarea')).toHaveValue(JSON.stringify(request.payload));
 await api(apiRoute('pauseSession',{sessionId:sid}).path,'POST');await wait.locator('button').click();
 await until(()=>api(apiRoute('getJob',{sessionId:sid,jobId:jid}).path),v=>v.workflowWaits[0].state==='ready');await page.waitForTimeout(600);assert.equal((await api(apiRoute('getJob',{sessionId:sid,jobId:jid}).path)).summary.state,'waiting');
 const before=await api(apiRoute('sessionSnapshot',{sessionId:sid}).path);assert.equal((await api(apiRoute('signalWorkflow',{sessionId:sid,jobId:jid}).path,'POST',request)).state,'ready');assert.deepEqual(await api(apiRoute('sessionSnapshot',{sessionId:sid}).path),before);
 const conflict=await response(apiRoute('signalWorkflow',{sessionId:sid,jobId:jid}).path,'POST',{...request,payload:'different'});assert(!conflict.ok);assert.equal((await conflict.json()).error.code,'workflow.signalConflict');
 const foreign=(await api(apiRoute('createSession').path,'POST',{recipe:{id:'waits',revision:1},workspaceId:'work'})).id;
 assert(!(await response(apiRoute('signalWorkflow',{sessionId:foreign,jobId:jid}).path,'POST',request)).ok);
 await page.screenshot({path:`${evidence}/wait-${language}.png`,fullPage:true});
 if(language==='en'){
   const frozen=snapshot.configSnapshot.workflowDefinitions.child;
   const next={...frozen,revision:2,nodes:[...frozen.nodes,{id:'later',kind:'value',config:{},dependsOn:[],input:{},maxAttempts:1,timeoutSeconds:10}]};
   const published=await fetch(url+apiRoute('publishConfig',{kind:'workflows'}).path,{method:'POST',headers:{Authorization:'Bearer '+token,'Armillary-Protocol':'2.0','If-Match':'1','Content-Type':'application/json'},body:JSON.stringify(next)});
   assert(published.ok,await published.text());
   await page.goto('about:blank');
 }
 await api(apiRoute('resumeSession',{sessionId:sid}).path,'POST');const done=await until(()=>api(apiRoute('getJob',{sessionId:sid,jobId:jid}).path),v=>v.summary.state==='completed');assert(done.workflowSteps.every(s=>s.attempt===1));
 if(language==='en'){
   await page.goto(url);await chooseSession(page,sid);await inspectSession(page,'work');
   await page.locator('.job-list>button').filter({hasText:jid.slice(0,8)}).click();
   const graph=page.getByRole('region',{name:t('workflowExecutionGraph')});
   await pick(page,graph.getByRole('combobox'),'child');
   await expect(graph).toContainText('child@1');
   await expect(graph.locator('.workflow-board button')).toHaveCount(2);
   assert.deepEqual(done.preview.job.prepared.composition.definitions.child,snapshot.configSnapshot.workflowDefinitions.child);
   assert.deepEqual((await api(apiRoute('getJob',{sessionId:sid,jobId:jid}).path)).workflowSteps,done.workflowSteps);
 }
 const ref=done.outcome.artifacts[0],artifact=await response(apiRoute('getArtifact',{artifactId:ref.id},{sessionId:sid}).path);assert(artifact.ok);const bytes=Buffer.from(await artifact.arrayBuffer());assert.equal(createHash('sha256').update(bytes).digest('hex'),ref.sha256);assert.deepEqual(JSON.parse(bytes),request.payload);
 await expect(page.locator('#message')).toHaveValue('unsent 草稿 ē');assert.deepEqual((await api(apiRoute('sessionSnapshot',{sessionId:sid}).path)).configSnapshot,snapshot.configSnapshot);
 await openModule(page,t('configuration'));await pick(page,page.locator('.config-navigation > label .select-trigger'),'workflows');await chooseConfig(page,'child · 1');await page.locator('.config-mode button').first().click();await expect(page.locator('[data-field="nodes/0/kind"] .select-trigger')).toHaveAttribute('data-value','wait');await expect(page.locator('[data-field="nodes/0/config/signal"] input')).toHaveValue('continue');
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
 reports.push({language,passed:true,signalForm:true,invalidJsonPreservesDraft:true,pauseStoresWithoutDispatch:true,idempotentDelivery:true,conflictAndOwnership:true,sameAttempt:true,artifactVerified:true,dynamicWaitForm:true,draftPreserved:true,offlineResources:true,narrowViewport:language==='la'});await context.close();
}}finally{await browser.close();}
writeFileSync(evidence+'/waits-browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports));
