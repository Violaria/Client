import {translator} from '../web/src/l10n.ts';
import { chooseSession, inspectSession, pick } from './sessionBrowser.mjs';
import {chromium,expect} from '@playwright/test';
import {readFileSync,writeFileSync,rmSync} from 'node:fs';
import assert from 'node:assert/strict';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.CAP_TEST_URL,token=readFileSync(process.env.CAP_TEST_TOKEN,'utf8').trim(),evidence=process.env.CAP_TEST_EVIDENCE,work=process.env.FLOW_TEST_WORKSPACE,cases=JSON.parse(readFileSync(process.env.FLOW_TEST_CASES,'utf8'));
async function api(path,method='GET',body){const r=await fetch(url+path,{method,headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0",...(body?{'Content-Type':'application/json'}:{}),...(path.endsWith('/runs')?{'Idempotency-Key':crypto.randomUUID()}:{})},body:body?JSON.stringify(body):undefined});assert(r.ok,await r.clone().text());return r.json();}
async function waitFor(get,predicate){for(let i=0;i<150;i++){const value=await get();if(predicate(value))return value;await new Promise(r=>setTimeout(r,100));}throw Error('Timed out waiting for workflow');}
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{for(const investigation of cases){
 const language=investigation.language;
 for(const name of ['agent.txt','direct.txt'])rmSync(`${work}/${name}`,{force:true});
 const session=(await api(apiRoute('createSession').path,'POST',{recipe:{id:'agents',revision:1},workspaceId:'work'})).id;
 const context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:950}}),page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',e=>errors.push(e.message));await context.route('**/*',r=>{const u=new URL(r.request().url());if(['http:','https:'].includes(u.protocol)&&u.origin!==url){external.push(u.origin);return r.abort();}return r.continue();});
 await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session);await page.locator('#message').waitFor();
 const frozen=(await api(apiRoute('sessionSnapshot',{sessionId:session}).path)).configSnapshot.workflowDefinitions.main;
 const candidate={...frozen,id:'UnpublishedEffects'};
 await api(apiRoute('createRun',{sessionId:session}).path,'POST',{input:'trial',workflow:{workflow:'trial',input:{},candidate}}).catch(async()=>{throw Error('Run creation failed');});
 await expect(page.locator('.conversation .decision-bank .approval')).toHaveCount(1);await page.locator('.conversation .decision-bank .approval button.primary').click();
 const jobs=await waitFor(()=>api(apiRoute('listJobs',{sessionId:session}).path),v=>v.items.length>0),job=jobs.items[0].id;
 await waitFor(()=>api(apiRoute('sessionSnapshot',{sessionId:session}).path),v=>v.approvals.filter(a=>a.status==='pending'&&a.workflow).length===2);
 await page.locator('#message').fill('unsent 草稿 ē');await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:job.slice(0,8)}).click();
 for(const path of ['write','review/agent']){
  const step=page.locator('.job-detail>section>details').filter({has:page.locator(':scope>summary code',{hasText:new RegExp('^'+path+'$')})});await step.locator(':scope>summary').click();await step.locator('.workflow-activity>button').click();
  const activity=step.locator('.workflow-activity details').filter({has:page.locator('.approval')});await expect(activity).toHaveCount(1);await activity.locator(':scope>summary').click();await expect(activity.locator('.approval')).toContainText(path);await expect(activity.locator('.approval')).toContainText(job);await activity.locator('button.primary').click();
 }
 await waitFor(()=>api(apiRoute('getJob',{sessionId:session,jobId:job}).path),v=>v.summary.state==='completed');assert.equal(readFileSync(`${work}/direct.txt`,'utf8'),'armillary-direct-evidence');assert.equal(readFileSync(`${work}/agent.txt`,'utf8'),'armillary-node-evidence');await expect(page.locator('#message')).toHaveValue('unsent 草稿 ē');
 await page.screenshot({path:`${evidence}/effects-${language}.png`,fullPage:true});
 // Inspect the persisted unknown-effect fixture. The form records evidence only.
 await chooseSession(page,investigation.session);await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:investigation.job.slice(0,8)}).click();
 const step=page.locator('.job-detail>section>details').filter({has:page.locator(':scope>summary code',{hasText:/^write$/})});await step.locator(':scope>summary').click();await step.locator('.workflow-activity>button').click();await step.locator('.workflow-activity details>summary').first().click();
 const form=step.locator('.workflow-activity form');await expect(form).toHaveCount(1);await form.locator('textarea').nth(0).fill('Verified original file mutation and stored receipt');await form.locator('textarea').nth(1).fill(JSON.stringify(investigation.result));await form.locator('button').click();
 await waitFor(()=>api(apiRoute('getJob',{sessionId:investigation.session,jobId:investigation.job}).path),v=>v.summary.state==='interrupted');writeFileSync(`${work}/direct.txt`,'later external edit');
 await page.screenshot({path:`${evidence}/investigation-${language}.png`,fullPage:true});
 await page.getByRole('button',{name:translator(language)('resumeWorkflow'),exact:true}).click();await waitFor(()=>api(apiRoute('getJob',{sessionId:investigation.session,jobId:investigation.job}).path),v=>v.summary.state==='completed');assert.equal(readFileSync(`${work}/direct.txt`,'utf8'),'later external edit');
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
 reports.push({language,passed:true,ownedApprovals:true,filePreviews:true,investigationForm:true,explicitResume:true,noReplay:true,draftPreserved:true,offlineResources:true,narrowViewport:language==='la'});await context.close();
}}finally{await browser.close();}
writeFileSync(evidence+'/effects-browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports));
