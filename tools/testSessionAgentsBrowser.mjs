import { openModule, chooseSession, inspectSession, leaveInspection, chooseConfig, pick } from './sessionBrowser.mjs';
import {chromium,expect} from '@playwright/test';
import {readFileSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {translator} from '../web/src/l10n.ts';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.AGENT_TEST_URL,token=readFileSync(process.env.AGENT_TEST_TOKEN,'utf8').trim(),session=process.env.AGENT_TEST_SESSION,evidence=process.env.AGENT_TEST_EVIDENCE;
async function api(path){const r=await fetch(url+path,{headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0"}});assert(r.ok);return r.json();}
const before=await api(apiRoute('sessionSnapshot',{sessionId:session}).path),browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{for(const language of ['en','zh-Hans','la']){
 const t=translator(language),context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:950}}),page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',e=>errors.push(e.message));await context.route('**/*',r=>{const u=new URL(r.request().url());if(['http:','https:'].includes(u.protocol)&&u.origin!==url){external.push(u.origin);return r.abort();}return r.continue();});
 await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session);await page.locator('#message').waitFor();await page.locator('#message').fill('unsent 草稿 ē');
 const panel=page.locator('.agents-panel');await inspectSession(page,'work');await panel.locator(':scope>details>summary').click();await expect(panel.locator('.agent-list article').first()).toBeVisible();
 await panel.locator('.agent-list article>button').first().click();const detail=panel.locator('section[aria-label]');
 await detail.locator(':scope>.actions button').filter({hasText:language==='en'?'Model and tool activity':language==='zh-Hans'?'模型与工具活动':'Actiones'}).click();await expect(detail.locator('details').first()).toBeVisible();
 // Use stable position for the private transcript action; labels are localized.
 await detail.locator(':scope>.actions button').last().click();await expect(detail.locator('.message').first()).toBeVisible();
 const form=panel.locator('.agent-form');await form.locator('textarea').fill('Agent draft 星 ē');await form.locator('input[type=number]').first().fill('0');
 await page.reload();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session);await inspectSession(page,'work');await panel.locator(':scope>details>summary').click();await expect(form.locator('textarea')).toHaveValue('Agent draft 星 ē');await expect(form.locator('input[type=number]').first()).toHaveValue('0');
 await form.locator('input[type=number]').first().fill('8');await expect(form.locator('button[type=submit]')).toBeEnabled();
 await expect(page.locator('#message')).toHaveValue('unsent 草稿 ē');await page.screenshot({path:`${evidence}/agents-${language}.png`,fullPage:true});assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
 await leaveInspection(page);await openModule(page,t('configuration'));await pick(page,page.locator('.config-navigation > label .select-trigger'),'agents');await chooseConfig(page,'fileHelper · 1');await expect(page.locator('[data-field="modelBinding"] .select-trigger')).toHaveAttribute('data-value','{"id":"esmeralda","revision":1}');
 assert.deepEqual(errors,[]);assert.deepEqual(external,[]);reports.push({language,passed:true,activityAndTranscript:true,draftAndPartialBudgetRestored:true,definitionForm:true,offlineResources:true,narrowViewport:language==='la'});await context.close();
}
assert.deepEqual((await api(apiRoute('sessionSnapshot',{sessionId:session}).path)).configSnapshot,before.configSnapshot);
}finally{await browser.close();}
writeFileSync(evidence+'/browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports));
