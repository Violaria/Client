import { chooseSession, inspectSession, pick } from './sessionBrowser.mjs';
import { chromium } from 'playwright';
import { readFileSync, writeFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { translator } from '../web/src/l10n.ts';
import { route as apiRoute } from '../web/src/routes.ts';
const url = process.env.PANEL_URL, token = readFileSync(process.env.PANEL_TOKEN, 'utf8').trim(), evidence = process.env.PANEL_EVIDENCE;
async function api(target, method='GET', body) {
  const response = await fetch(url + target.path, {method, headers: {Authorization: `Bearer ${token}`, 'Armillary-Protocol':'2.0', 'Content-Type':'application/json'}, body:body === undefined ? undefined : JSON.stringify(body)});
  const value = await response.json(); assert(response.ok, JSON.stringify(value)); return value;
}
async function until(check) { for(let n=0;n<200;n++) { if(await check()) return; await new Promise(r=>setTimeout(r,50)); } throw Error('Timeout'); }
const browser = await chromium.launch({headless:true, ...(process.env.CHROMIUM_EXECUTABLE ? {executablePath:process.env.CHROMIUM_EXECUTABLE} : {})});
const reports=[];
try { for(const language of ['en','zh-Hans','la']) {
  const t=translator(language), context=await browser.newContext({viewport:{width:language === 'la' ? 450 : 1360,height:950},permissions:['clipboard-read','clipboard-write']});
  const page=await context.newPage(), errors=[], external=[], posts=[];
  page.on('pageerror',error=>errors.push(error.message));
  await context.route('**/*',route=> {const address=new URL(route.request().url()); if(['http:','https:'].includes(address.protocol) && address.origin !== url) {external.push(address.origin);return route.abort();} return route.continue();});
  const session=await api(apiRoute('createSession'),'POST',{recipe:{id:'jobs',revision:1},workspaceId:'work'});
  await page.goto(url);
  await page.locator('.login-switch').click();
  await page.getByLabel('Key',{exact:true}).fill(token);
  await page.locator('.login form .primary').click();
  await pick(page,page.locator('header .language .select-trigger'),language);
  await chooseSession(page,session.id);
  const path=`browser-${language}.txt`;
  await page.locator('#message').fill(JSON.stringify({path}));
  await page.locator('form.composer button.primary').click();
  await page.locator('.approval .job-preview').waitFor();
  await page.locator('.approval button').first().click();
  await page.locator('.approval').waitFor({state:'detached'});
  await until(async()=> (await api(apiRoute('listJobs',{sessionId:session.id}))).items.length === 1);
  const job=(await api(apiRoute('listJobs',{sessionId:session.id}))).items[0].id;
  await until(async()=> (await api(apiRoute('sessionSnapshot',{sessionId:session.id}))).runs.at(-1)?.state === 'completed');
  await page.locator('#message').fill('conversation draft 草稿');
  await inspectSession(page,'work');
  await page.locator('.job-list>button').filter({hasText:job.slice(0,8)}).click();
  const title=await page.title();
  await page.evaluate(()=>navigator.clipboard.writeText('sentinel'));
  await page.getByRole('button',{name:t('terminalPanel'),exact:true}).click();
  await page.locator('.terminal-screen').scrollIntoViewIfNeeded();
  await until(async()=> (await page.locator('.terminal-screen').textContent()).includes('READY') || await page.locator('.terminal-job [role="alert"]').isVisible());
  if(await page.locator('.terminal-job [role="alert"]').isVisible()) {
    // Job acceptance precedes holder readiness; reconnect is an explicit read action.
    await until(async()=> {try{return (await api(apiRoute('observeJob',{sessionId:session.id,jobId:job}))).value.state==='running';}catch{return false;}});
    await page.getByRole('button',{name:t('terminalRefresh'),exact:true}).click();
  }
  await page.locator('.terminal-screen').filter({hasText:'READY'}).waitFor();
  await page.getByText(t('terminalReported'), { exact: false }).waitFor();
  assert.equal(await page.title(),title);
  assert.equal(await page.evaluate(()=>navigator.clipboard.readText()),'sentinel');
  const target=apiRoute('interactJob',{sessionId:session.id,jobId:job});
  let lose=true;
  await context.route(url+target.path,async route=> {
    posts.push(route.request().postDataJSON());
    if(lose) {lose=false;const response=await route.fetch();assert(response.ok());return route.abort();}
    return route.continue();
  });
  const draft=page.getByLabel(t('terminalDraft'),{exact:true});
  await draft.fill('输入 é');
  await page.setViewportSize({width:language==='la'?420:1200,height:850});
  await page.waitForTimeout(400); assert.equal(posts.length,0);
  await page.getByRole('button',{name:t('terminalSendLine'),exact:true}).click();
  await page.locator('.terminal-job [role="alert"]').waitFor();
  await page.waitForTimeout(450); assert.equal(posts.length,1);
  assert.equal(await draft.inputValue(),'输入 é');
  assert(await page.getByRole('button',{name:t('terminalSendLine'),exact:true}).isDisabled());
  await page.getByRole('button',{name:t('terminalPanel'),exact:true}).click();
  await page.getByRole('button',{name:t('terminalPanel'),exact:true}).click();
  await page.locator('.terminal-screen').scrollIntoViewIfNeeded();
  await page.locator('.terminal-screen').filter({hasText:'ACK:'}).waitFor();
  assert.equal(posts.length,1);
  await page.getByRole('button',{name:t('terminalRetry'),exact:true}).click();
  await until(()=>Promise.resolve(posts.length===2));
  assert.deepEqual(posts[0],posts[1]);
  await until(async()=>!(await page.getByRole('button',{name:t('terminalSendLine'),exact:true}).isDisabled()));
  assert.equal(readFileSync(process.env.PANEL_WORK+'/'+path,'utf8'),'输入 é\n');
  await page.getByLabel(t('terminalRows'),{exact:true}).fill('20');
  await page.getByLabel(t('terminalColumns'),{exact:true}).fill('60');
  await page.getByRole('button',{name:t('terminalResize'),exact:true}).click();
  await until(async()=> (await api(apiRoute('observeJob',{sessionId:session.id,jobId:job}))).value.size.columns === 60);
  assert.equal(posts.length,3);
  const before=await api(apiRoute('observeJob',{sessionId:session.id,jobId:job}));
  await page.getByRole('button',{name:t('terminalDetach'),exact:true}).click();
  await page.waitForTimeout(350);
  assert.equal((await api(apiRoute('getJob',{sessionId:session.id,jobId:job}))).summary.state,'running');
  await page.getByRole('button',{name:t('terminalAttach'),exact:true}).click();
  await page.waitForTimeout(350);
  assert.equal((await api(apiRoute('observeJob',{sessionId:session.id,jobId:job}))).value.identity.instanceId,before.value.identity.instanceId);
  assert.equal(await page.locator('#message').inputValue(),'conversation draft 草稿');
  await page.screenshot({path:evidence+`/terminal-panel-${language}.png`,fullPage:true});
  await page.locator('.terminal-job').screenshot({path:evidence+`/terminal-surface-${language}.png`});
  // Restore a named Job view and verify its detail is selected without a list click.
  await page.evaluate(({session,job})=> {
    const key=Object.keys(localStorage).find(key=>key.startsWith('armillary.workbench/'));
    if(!key) throw Error('Missing saved workbench');
    const layout=JSON.parse(localStorage.getItem(key));
    const space=layout.spaces.find(space=>space.id===layout.active);
    const tab=space.tabs.find(tab=>tab.id===space.active);
    tab.views[tab.focus]={kind:'job',session,job};
    localStorage.setItem(key,JSON.stringify(layout));
  },{session:session.id,job});
  await page.reload();
  await page.locator('.session-home .arrange').click();
  await page.locator('.job-detail').filter({hasText:job}).waitFor();
  await page.getByRole('button',{name:t('terminalPanel'),exact:true}).click();
  await page.locator('.terminal-screen').scrollIntoViewIfNeeded();
  await page.locator('.terminal-screen').filter({hasText:'ACK:'}).waitFor();
  assert.equal(posts.length,3);

  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1));
  assert.deepEqual(errors,[]); assert.deepEqual(external,[]);
  await api(apiRoute('cancelJob',{sessionId:session.id,jobId:job}),'POST');
  reports.push({language,inputOnce:true,retainedLostReply:true,exactRetry:true,explicitResize:true,safeOutput:true,inertPasteAndViewport:true,detachedJobAlive:true,namedWorkbenchJob:true,offlineResources:true,reportedExternalState:true});
  await context.close();
}} catch (error) {
  for(const context of browser.contexts()) for(const page of context.pages()) {
    await page.screenshot({path:evidence+'/terminal-panel-failure.png',fullPage:true});
    writeFileSync(evidence+'/terminal-panel-failure.txt',await page.locator('body').innerText());
    writeFileSync(evidence+'/terminal-panel-failure.html',await page.locator('.terminal-screen').innerHTML().catch(()=>''));
  }
  throw error;
} finally { await browser.close(); }
writeFileSync(evidence+'/terminal-panels-browser.json',JSON.stringify(reports,null,2)+'\n');
console.log(JSON.stringify(reports,null,2));
