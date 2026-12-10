import { openModule, chooseSession, inspectSession, chooseConfig, pick } from './sessionBrowser.mjs';
import {chromium,expect} from '@playwright/test';
import {readFileSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.CAP_TEST_URL,token=readFileSync(process.env.CAP_TEST_TOKEN,'utf8').trim(),session=process.env.CAP_TEST_SESSION,evidence=process.env.CAP_TEST_EVIDENCE,job=process.env.FLOW_TEST_JOB;
async function api(path){const response=await fetch(url+path,{headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':'2.0'}});assert(response.ok);return response.json();}
const path=apiRoute('getJob',{sessionId:session,jobId:job}).path,before=await api(path);
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{for(const language of ['en','zh-Hans','la']){
 const context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:950}}),page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',error=>errors.push(error.message));
 await context.route('**/*',route=>{const target=new URL(route.request().url());if(['http:','https:'].includes(target.protocol)&&target.origin!==url){external.push(target.origin);return route.abort();}return route.continue();});
 await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);
 await chooseSession(page,session);await page.locator('#message').fill('Escapement 草稿 ē');
 await inspectSession(page,'work');await page.locator('.job-list>button').filter({hasText:job.slice(0,8)}).click();
 const label={en:'Shared Workflow Budget','zh-Hans':'工作流共同预算',la:'Sumptus Communes Ordinis Operum'}[language];
 await expect(page.getByRole('region',{name:label,exact:true})).toContainText('6 / 10');
 const steps=page.getByRole('region',{name:{en:'Workflow steps','zh-Hans':'流程步骤',la:'Gradūs ordinis operum'}[language],exact:true});
 await expect(steps.locator(':scope>details')).toHaveCount(16);
 const graph=steps.locator('.workflow-board');
 const scope=steps.locator('.select-trigger').first();
 await pick(page,scope,'refine/iterations/1');
 await graph.getByRole('button',{name:/^write /}).click();
 await steps.locator('section').first().getByRole('button',{name:/1 ·/}).click();
 const iteration=steps.locator(':scope>details').filter({has:page.locator('summary code',{hasText:/^refine\/iterations\/1\/write$/})});
 await expect(iteration).toHaveAttribute('open','');await expect(iteration).toContainText({en:'Iteration','zh-Hans':'轮次',la:'Iteratio'}[language]);
 await context.setOffline(true);await context.setOffline(false);
 await expect(page.locator('#message')).toHaveValue('Escapement 草稿 ē');
 await openModule(page,{en:'Configuration','zh-Hans':'配置',la:'Configuratio'}[language]);await pick(page,page.locator('.config-navigation > label .select-trigger'),'workflows');await chooseConfig(page,'escapementReview · 1');await page.locator('.config-mode button').first().click();
 await page.screenshot({path:`${evidence}/configuration-${language}.png`,fullPage:true});
 writeFileSync(`${evidence}/configuration-${language}-fields.json`,JSON.stringify(await page.locator('[data-field]').evaluateAll(fields=>fields.map(field=>field.getAttribute('data-field'))),null,2));
 const limit=page.locator('[data-field="nodes/2/config/maxIterations"] input');await expect(limit).toHaveValue('3');await limit.fill('17');await limit.blur();await expect(limit).toHaveAttribute('aria-invalid','true');await limit.fill('3');await limit.blur();
 await page.screenshot({path:`${evidence}/orchestration-${language}.png`,fullPage:true});
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.deepEqual(await api(path),before);
 reports.push({language,iterations:true,budget:true,loopForm:true,draftRetained:true,observationUnchanged:true,offlineResources:true});await context.close();
}}finally{await browser.close();}
writeFileSync(`${evidence}/orchestration-browser.json`,JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports));
