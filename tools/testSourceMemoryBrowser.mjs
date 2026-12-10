import { openModule, chooseSession, inspectSession, pick } from './sessionBrowser.mjs';
import {chromium,expect} from '@playwright/test';
import {readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import assert from 'node:assert/strict';
import {translator} from '../web/src/l10n.ts';
const url=process.env.MEMORY_TEST_URL,token=readFileSync(process.env.MEMORY_TEST_TOKEN,'utf8').trim(),session=process.env.MEMORY_TEST_SESSION,evidence=process.env.MEMORY_TEST_EVIDENCE;
mkdirSync(evidence,{recursive:true});
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{
 for(const language of ['en','zh-Hans','la']){
  const t=translator(language),context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:950}}),page=await context.newPage(),errors=[],external=[];
  page.on('pageerror',error=>errors.push(error.message));
  await context.route('**/*',route=>{const target=new URL(route.request().url());if(['http:','https:'].includes(target.protocol)&&target.origin!==url){external.push(target.origin);return route.abort();}return route.continue();});
  // Exercise the same strong-random fallback needed by non-secure LAN pages.
  await context.addInitScript(()=>{Object.defineProperty(Crypto.prototype,'randomUUID',{value:undefined,configurable:true});});
  await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();
  await pick(page,page.locator('header .language .select-trigger'),language);
  await openModule(page,t('sourceMemoryTitle'));
  await pick(page,page.getByRole('combobox',{name:t('sourceMemoryArchives'),exact:true}),'browser@1');
  const panel=page.locator('.source-memory'),sourceId='browser-'+language,original=`Original ${language}: port 51879. 中文原文 Saturnus.`,item=panel.locator('.memory-source').filter({hasText:sourceId});
  const importer=page.locator('dialog.memory-dialog[open]');
  await panel.locator('.memory-card-head').getByRole('button',{name:t('sourceMemoryImport'),exact:true}).click();await importer.getByLabel(t('sourceMemorySourceId'),{exact:true}).fill(sourceId);await importer.getByLabel(t('sourceMemoryOriginal'),{exact:true}).fill(original);await importer.getByRole('button',{name:t('sourceMemoryImport'),exact:true}).click();
  await expect(item).toHaveCount(1);await item.getByRole('button',{name:t('sourceMemoryRead'),exact:true}).click();await expect(panel.locator('.memory-original pre')).toHaveText(original);await panel.locator('.memory-original').getByRole('button',{name:t('dismiss'),exact:true}).click();await expect(importer).toHaveCount(0);
  const rebuild=page.locator('dialog.memory-dialog[open]');await panel.locator('.memory-status .memory-card-head').getByRole('button',{name:t('sourceMemoryRebuild'),exact:true}).click();
  const accepted=page.waitForResponse(r=>r.url().endsWith('/memory/indexes/rebuild')&&r.request().method()==='POST');await rebuild.getByRole('button',{name:t('sourceMemoryRebuild'),exact:true}).click();const generation=await (await accepted).json();assert(generation.id);
  const progress=panel.locator('.memory-generation').filter({hasText:generation.id});await expect(progress).toContainText(t('stateReady'),{timeout:30000});
  await panel.getByLabel(t('sourceMemoryQuery'),{exact:true}).fill('51879');await panel.getByRole('button',{name:t('sourceMemorySearch'),exact:true}).click();
  const results=panel.locator('section').filter({has:page.getByRole('heading',{name:t('sourceMemorySearch'),exact:true})});await expect(results.locator('.memory-source').filter({hasText:sourceId})).toHaveCount(1,{timeout:20000});
  await page.screenshot({path:evidence+`/source-memory-${language}.png`,fullPage:true});
  await page.reload();await openModule(page,t('sourceMemoryTitle'));await pick(page,page.getByRole('combobox',{name:t('sourceMemoryArchives'),exact:true}),'browser@1');
  await expect(item).toHaveCount(1);await item.getByRole('button',{name:t('sourceMemoryDelete'),exact:true}).click();await page.locator('dialog.memory-confirm').getByRole('button',{name:t('sourceMemoryDelete'),exact:true}).click();await expect(item).toContainText(t('stateDeleted'));
  await openModule(page,t('sessions'));await chooseSession(page,session);
  await inspectSession(page,'configuration');
  const selection=page.locator('.conversation details.context-measurement').filter({has:page.locator('summary').filter({hasText:t('sourceMemoryTitle')})});await selection.locator('summary').click();await expect(selection).toContainText(t('sourceMemoryTransient'));
  const overflow=await page.evaluate(()=>({width:innerWidth,scroll:document.documentElement.scrollWidth,items:[...document.querySelectorAll('body *')].filter(e=>e.getBoundingClientRect().right>innerWidth+1).slice(0,12).map(e=>({tag:e.tagName,cls:e.className,width:e.getBoundingClientRect().width}))}));await page.screenshot({path:evidence+`/source-memory-context-${language}.png`,fullPage:true});assert(overflow.scroll<=overflow.width+1,JSON.stringify(overflow));assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
  reports.push({language,importReadDelete:true,indexProgress:true,lexicalSearch:true,reload:true,frozenContributionVisible:true,noExternalResources:true,randomUuidFallback:true});await context.close();
 }
}finally{await browser.close();}
writeFileSync(evidence+'/source-memory-browser.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports));
