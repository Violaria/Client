import { chooseSession, pick } from './sessionBrowser.mjs';
import {chromium} from 'playwright';
import {readFileSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {route as apiRoute} from '../web/src/routes.ts';
const url=process.env.FILE_TEST_URL, token=readFileSync(process.env.FILE_TEST_TOKEN,'utf8').trim(), work=process.env.FILE_TEST_WORKSPACE, evidence=process.env.FILE_TEST_EVIDENCE;
async function api(path,method='GET',body,expected=200){const r=await fetch(url+path,{method,headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0",'Content-Type':'application/json'},body:body===undefined?undefined:JSON.stringify(body)});const value=await r.json();if(expected===200)assert(r.ok,JSON.stringify(value));else assert.equal(r.status,expected);return value;}
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})});
const reports=[];
try {
 for(const language of ['en','zh-Hans','la']) {
  const context=await browser.newContext({viewport:{width:language==='la'?390:1360,height:900}});const page=await context.newPage();const errors=[],external=[],decisions=[];
  page.on('pageerror',e=>errors.push(e.message));page.on('request',r=>{if(r.method()==='POST'&&r.url().includes('/approvals/'))decisions.push(r.postDataJSON());});
  await context.route('**/*',route=>{const target=new URL(route.request().url());if(['http:','https:'].includes(target.protocol)&&target.origin!==url){external.push(target.origin);return route.abort();}return route.continue();});
  const session=await api(apiRoute('createSession').path,'POST',{recipe:{id:'files',revision:1},workspaceId:'work'});const path=`browser-${language}.txt`;
  await page.goto(url);await page.locator('.login-switch').click();await page.getByLabel('Key',{exact:true}).fill(token);await page.locator('.login form .primary').click();await pick(page,page.locator('header .language .select-trigger'),language);await chooseSession(page,session.id);await page.locator('#message').waitFor();
  for(const action of ['create','edit','stale','deny']) {
   if(['stale','deny'].includes(action))writeFileSync(work+'/'+path,'Armillary 星月 ē');
   await page.locator('#message').fill(JSON.stringify({action,path}));await page.locator('form.composer button.primary').click();
   const approval=page.locator('.approval');await approval.waitFor({timeout:20000});await approval.locator('.file-diff').waitFor();
   const snap=await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path), pending=snap.approvals.find(a=>a.status==='pending');assert(pending?.preview);assert.equal(await approval.locator('.file-diff').textContent(),pending.preview.fileChange.diff);
   assert((await approval.textContent()).includes(pending.preview.digest));
   if(action==='create') {
    const reader=page.locator('.conversation .messages');
    const glass=await reader.boundingBox();
    const decision=await approval.boundingBox();
    assert(glass && decision);
    if(language==='la')assert(decision.y>=glass.y+glass.height-1,'compact approval follows transcript');
    else assert(decision.x>=glass.x+glass.width-1,'wide approval beside transcript');
    await page.locator('.conversation .transcript-panel').screenshot({path:evidence+`/file-decision-${language}.png`});
    const verification=approval.locator('.file-change details');
    assert.equal(await verification.locator('code').last().isVisible(),false);
    await verification.locator('summary').click();
    assert.equal(await verification.locator('code').last().textContent(),pending.preview.digest);
    await verification.locator('summary').click();
    // An old client cannot blindly approve, and the failed decision remains pending.
    const endpoint=apiRoute('decideApproval',{approvalId:pending.id}).path;
    for(const body of [{decision:'approve'},{decision:'approve',previewDigest:'0'.repeat(64)}]) {
     const response=await fetch(url+endpoint,{method:'POST',headers:{Authorization:`Bearer ${token}`,'Armillary-Protocol':"2.0",'Content-Type':'application/json'},body:JSON.stringify(body)});
     assert(!response.ok);assert.equal((await response.json()).error.code,'approval.previewMismatch');
    }
    assert.equal((await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path)).approvals.find(a=>a.id===pending.id).status,'pending');
    await page.screenshot({path:evidence+`/file-preview-${language}.png`,fullPage:true});
   }
   if(action==='stale')writeFileSync(work+'/'+path,'external browser edit\n');
   await approval.locator('button').nth(action==='deny'?1:0).click();await approval.waitFor({state:'detached'});
   assert.equal(await page.locator('.conversation .decision-bank').count(),0);
   const widths=await page.locator('.conversation .transcript-panel').evaluate(panel=>({
     transcript:panel.querySelector('.messages').getBoundingClientRect().width,
     panel:panel.getBoundingClientRect().width,
   }));
   assert(Math.abs(widths.transcript-widths.panel)<=1,`resolved transcript spans the pane: ${JSON.stringify(widths)}`);
   for(let n=0;n<100;n++){const s=await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path);if(s.runs.at(-1)?.state==='completed')break;await new Promise(r=>setTimeout(r,50));}
   const after=await api(apiRoute('sessionSnapshot',{sessionId:session.id}).path);assert.equal(after.runs.at(-1).state,'completed');assert.equal(decisions.at(-1).previewDigest,pending.preview.digest);
   const expected=action==='create'||action==='deny'?'Armillary 星月 ē':action==='edit'?'Armillary 星环 ē':'external browser edit\n';assert.equal(readFileSync(work+'/'+path,'utf8'),expected);
   if(['create','edit'].includes(action)){await page.locator('.tool-event[data-receipt="fileChange"]').last().click();await page.locator('.file-receipt').first().waitFor();await page.locator('.session-inspector[open] .inspector-head button').click();}
  }
  await page.reload();await chooseSession(page,session.id);await page.locator('.tool-event[data-receipt="fileChange"]').last().click();await page.locator('.file-receipt').first().waitFor();await page.locator('.session-inspector[open] .inspector-head button').click();assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1));
  assert.deepEqual(errors,[]);assert.deepEqual(external,[]);reports.push({language,passed:true,digestBoundApproval:true,missingOrWrongDigestRejected:true,createEditStaleDeny:true,receiptSurvivesReload:true,offlineResources:true});await context.close();
 }
} finally {await browser.close();}
writeFileSync(evidence+'/file-browser-acceptance.json',JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports,null,2));
