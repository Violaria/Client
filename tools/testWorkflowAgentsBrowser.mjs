import { openModule, chooseSession, inspectSession, chooseConfig, pick } from './sessionBrowser.mjs';
import {chromium,expect} from '@playwright/test';
import {readFileSync,writeFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
import {translator} from '../web/src/l10n.ts';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.CAP_TEST_URL,token=readFileSync(process.env.CAP_TEST_TOKEN,'utf8').trim(),session=process.env.CAP_TEST_SESSION,evidence=process.env.CAP_TEST_EVIDENCE,job=process.env.FLOW_TEST_JOB;
async function api(path){const r=await fetch(url+path,{headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0"}});assert(r.ok);return r.json();}
const before=await api(apiRoute('sessionSnapshot',{sessionId:session}).path),view=await api(apiRoute('getJob',{sessionId:session,jobId:job}).path),agent=view.workflowSteps.find(s=>s.stepPath==='review/agent');
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{for(const language of ['en','zh-Hans','la']){
 const t=translator(language),context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:950},acceptDownloads:true}),page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',e=>errors.push(e.message));await context.route('**/*',r=>{const u=new URL(r.request().url());if(['http:','https:'].includes(u.protocol)&&u.origin!==url){external.push(u.origin);return r.abort();}return r.continue();});
 await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session);await page.locator('#message').waitFor();await page.locator('#message').fill('unsent 草稿 ē');
 await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:job.slice(0,8)}).click();
 const step=page.locator('.job-detail>section>details').filter({has:page.locator(':scope>summary code',{hasText:/^review\/agent$/})});await step.locator(':scope>summary').click();
 await step.locator('.workflow-activity>button').click();await expect(step.locator('.workflow-activity details')).toHaveCount(8);await step.locator('.workflow-activity .actions button').nth(1).click();await expect(step.locator('.workflow-activity details')).toHaveCount(3);await step.locator('.workflow-activity .actions button').first().click();await expect(step.locator('.workflow-activity details')).toHaveCount(8);
 await step.locator('.workflow-activity details>summary').first().click();await expect(step.locator('.workflow-activity')).toContainText('reviewer');
 const downloadEvent=page.waitForEvent('download');await step.locator('.artifact-actions button').first().click();const download=await downloadEvent;await download.saveAs(`${evidence}/agent-${language}.json`);assert.equal(createHash('sha256').update(readFileSync(`${evidence}/agent-${language}.json`)).digest('hex'),agent.output.artifacts[0].sha256);
 await expect(page.locator('#message')).toHaveValue('unsent 草稿 ē');await page.screenshot({path:`${evidence}/agent-${language}.png`,fullPage:true});
 await openModule(page,t('configuration'));await pick(page,page.locator('.config-navigation > label .select-trigger'),'recipes');await chooseConfig(page,'agents · 1');await expect(page.locator('[data-field="modelBindings/reviewer"] .select-trigger')).toHaveAttribute('data-value','{"id":"reviewer","revision":1}');
 await pick(page,page.locator('.config-navigation > label .select-trigger'),'workflows');await chooseConfig(page,'review · 1');await page.locator('.config-mode button').first().click();await expect(page.locator('[data-field="nodes/0/kind"] .select-trigger')).toHaveAttribute('data-value','agent');await expect(page.locator('[data-field="nodes/0/config/maxTokensPerTurn"] input')).toHaveValue('2048');
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.deepEqual((await api(apiRoute('sessionSnapshot',{sessionId:session}).path)).configSnapshot,before.configSnapshot);assert.deepEqual(await api(apiRoute('getJob',{sessionId:session,jobId:job}).path),view);
 reports.push({language,passed:true,nestedActivities:true,pagination:true,refresh:true,transcriptDownload:true,auxiliaryModelForm:true,dynamicNodeSchema:true,draftPreserved:true,offlineResources:true,narrowViewport:language==='la'});await context.close();
}}finally{await browser.close();}
writeFileSync(evidence+'/agents-browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports));
