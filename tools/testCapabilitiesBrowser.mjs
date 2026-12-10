import { chooseSession, inspectSession, leaveInspection, pick } from './sessionBrowser.mjs';
import {chromium} from 'playwright';
import {readFileSync,writeFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.CAP_TEST_URL,token=readFileSync(process.env.CAP_TEST_TOKEN,'utf8').trim(),session=process.env.CAP_TEST_SESSION,evidence=process.env.CAP_TEST_EVIDENCE;
const response=await fetch(url+apiRoute('sessionSnapshot',{sessionId:session}).path,{headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0"}});assert(response.ok);const snapshot=await response.json();
const ref=snapshot.messages.flatMap(m=>m.blocks.flatMap(b=>b.toolResult?.artifacts??[]))[0];assert(ref);
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{for(const language of ['en','zh-Hans','la']){
 const context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:950},acceptDownloads:true}),page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',error=>errors.push(error.message));await context.route('**/*',route=>{const u=new URL(route.request().url());if(['http:','https:'].includes(u.protocol)&&u.origin!==url){external.push(u.origin);return route.abort();}return route.continue();});
 await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session);await page.locator('#message').waitFor();
 const draft='composition 草稿 ē';await page.locator('#message').fill(draft);await inspectSession(page,'configuration');await page.locator('.composition-panel>button').click();await page.locator('.capability-card').last().waitFor();assert.equal(await page.locator('.capability-card').count(),3);
 const label={en:'Capability composition','zh-Hans':'能力组合',la:'Compositio facultatum'}[language];assert((await page.locator('.composition-panel').textContent()).includes(label));assert((await page.locator('.composition-panel').textContent()).includes('llama-nemotron-rerank-1b-v2'));
 await leaveInspection(page);const downloadPromise=page.waitForEvent('download');await page.locator('.message .artifact-actions button').first().click();const download=await downloadPromise;await download.saveAs(`${evidence}/result-${language}.json`);const data=readFileSync(`${evidence}/result-${language}.json`);assert.equal(createHash('sha256').update(data).digest('hex'),ref.sha256);assert.equal(JSON.parse(data).vectors.length,2);
 await inspectSession(page,'work');await page.locator('.job-list>button').first().click();await page.locator('.job-detail .artifact-actions button').waitFor();assert((await page.locator('.job-detail').textContent()).includes('capability'));
 await page.reload();await chooseSession(page,session);await page.locator('#message').waitFor();assert.equal(await page.locator('#message').inputValue(),draft);await inspectSession(page,'configuration');await page.locator('.composition-panel>button').click();await page.locator('.capability-card').last().waitFor();
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);await page.screenshot({path:`${evidence}/composition-${language}.png`,fullPage:true});
 reports.push({language,passed:true,composition:true,artifactDownloadVerified:true,jobArtifact:true,reloadDraft:true,offlineResources:true,narrowViewport:language==='la'});await context.close();
}}finally{await browser.close();}
writeFileSync(evidence+'/capabilities-browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports,null,2));
