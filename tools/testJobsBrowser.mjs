import { chooseSession, inspectSession, leaveInspection, pick } from './sessionBrowser.mjs';
import {chromium} from 'playwright';
import {readFileSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.JOB_TEST_URL,token=readFileSync(process.env.JOB_TEST_TOKEN,'utf8').trim(),evidence=process.env.JOB_TEST_EVIDENCE;
async function api(path,method='GET',body){const r=await fetch(url+path,{method,headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0",'Content-Type':'application/json'},body:body===undefined?undefined:JSON.stringify(body)});const v=await r.json();assert(r.ok,JSON.stringify(v));return v;}
async function until(check){for(let i=0;i<300;i++){if(await check())return;await new Promise(r=>setTimeout(r,50));}throw Error('Timeout');}
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})});const reports=[];
try{for(const language of ['en','zh-Hans','la']){
 const context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:950}}),page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',e=>errors.push(e.message));await context.route('**/*',route=>{const u=new URL(route.request().url());if(['http:','https:'].includes(u.protocol)&&u.origin!==url){external.push(u.origin);return route.abort();}return route.continue();});
 const session=await api(apiRoute('createSession').path,'POST',{recipe:{id:'jobs',revision:1},workspaceId:'work'});
 await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session.id);await page.locator('#message').waitFor();
 await page.locator('#message').fill(JSON.stringify({path:`browser-${language}.txt`,delay:6}));await page.locator('form.composer button.primary').click();await page.locator('.approval .job-preview').waitFor();const approval=(await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path)).approvals.find(a=>a.status==='pending');assert((await page.locator('.approval').textContent()).includes(approval.preview.digest));await page.locator('.approval button').first().click();await page.locator('.approval').waitFor({state:'detached'});
 await until(async()=>(await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path)).runs.at(-1)?.state==='completed');let list=await api(apiRoute('listJobs',{sessionId:session.id}).path);assert.equal(list.items[0].state,'running');const id=list.items[0].id;
 const draft='draft 草稿 ē';await page.locator('#message').fill(draft);await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:id.slice(0,8)}).click();await page.locator('.job-output').filter({hasText:'start 星月'}).waitFor();
 // Reopening the same job while an old cursor request is in flight must not
 // discard its initial output or import the obsolete response into the new view.
 let intercepted=false;
 await context.route(url+apiRoute('jobOutput',{sessionId:session.id,jobId:id},{after:'1'}).path,async route=>{if(!intercepted){intercepted=true;await new Promise(r=>setTimeout(r,700));}await route.continue();});
 await until(async()=>intercepted);await page.locator('.job-list>button').filter({hasText:id.slice(0,8)}).click();await page.locator('.job-output').filter({hasText:'start 星月'}).waitFor({timeout:10000});
 // Reload disconnects observation while the accepted job keeps running.
 await page.reload();await chooseSession(page,session.id);assert.equal(await page.locator('#message').inputValue(),draft);await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:id.slice(0,8)}).click();await page.locator('.job-output').filter({hasText:'end ē'}).waitFor({timeout:20000});
 assert.equal((await api(apiRoute('getJob',{sessionId:session.id,jobId:id}).path)).summary.state,'completed');
 const label={en:'Background jobs','zh-Hans':'后台任务',la:'Opera in recessu'}[language];assert((await page.locator('.jobs-panel').textContent()).includes(label));
 await leaveInspection(page);await page.locator('#message').fill(JSON.stringify({path:`browser-cancel-${language}.txt`,delay:25}));await page.locator('form.composer button.primary').click();await page.locator('.approval .job-preview').waitFor();await page.locator('.approval button').first().click();await page.locator('.approval').waitFor({state:'detached'});
 await until(async()=>(await api(apiRoute('listJobs',{sessionId:session.id}).path)).items.length===2);list=await api(apiRoute('listJobs',{sessionId:session.id}).path);const cancelled=list.items[0].id;await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:cancelled.slice(0,8)}).click();await page.locator('.job-output').filter({hasText:'start 星月'}).waitFor();await page.locator('.job-detail>button').click();await page.locator('.job-reconcile').waitFor();
 await page.locator('.job-reconcile textarea').nth(0).fill('Verified process termination and existing workspace file; no re-execution.');await page.locator('.job-reconcile textarea').nth(1).fill(JSON.stringify({content:{observed:'cancelled after initial write'},isError:true,artifacts:[]}));await page.locator('.job-reconcile button').click();await page.locator('.job-reconcile').waitFor({state:'detached'});assert.equal((await api(apiRoute('getJob',{sessionId:session.id,jobId:cancelled}).path)).summary.state,'failed');
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);await page.screenshot({path:evidence+`/jobs-${language}.png`,fullPage:true});reports.push({language,passed:true,reconnectAndDraft:true,output:true,cancelAndReconcile:true,offlineResources:true});await context.close();
}}finally{await browser.close();}
writeFileSync(evidence+'/jobs-browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports,null,2));
