import { openModule, chooseSession, inspectSession, chooseConfig, pick, failureCode, editCode } from './sessionBrowser.mjs';
import {chromium,expect} from '@playwright/test';
import {readFileSync,writeFileSync} from 'node:fs';
import assert from 'node:assert/strict';
import {translator} from '../web/src/l10n.ts';
import {GATEWAY_OPERATIONS,PROTOCOL_HEADER,PROTOCOL_VERSION} from '../vendor/armillaryProtocolTypescript/index.js';
import {route as apiRoute,tableRoute} from '../web/src/routes.ts';
const url=process.env.GATEWAY_TEST_URL,token=readFileSync(process.env.GATEWAY_TEST_TOKEN,'utf8').trim(),evidence=process.env.GATEWAY_TEST_EVIDENCE;
function fixtureConfig(context,url,headers) {
 const request=async (operation,parameters,options={})=>{
   const route=apiRoute(operation,parameters);
   const response=await context.request.fetch(url+route.path,{method:route.method,...options,headers:{...headers,...options.headers}});
   assert(response.ok(),`${operation}: ${response.status()} ${await response.text()}`);
   return response.json();
 };
 const publish=(kind,body)=>request('publishConfig',{kind},{headers:{'If-Match':String(body.revision-1)},data:body});
 return {request,publish};
}
async function inspectConfiguration({context,page,url,headers,t,language,evidence}) {
 const {request,publish}=fixtureConfig(context,url,headers);
 const prompt=`inspection-${language}`,old='Frozen instruction',updated='Revised instruction';
 await publish('prompts',{id:prompt,revision:1,content:old,variables:[]});
 const recipe=await request('getConfig',{kind:'recipes',configId:'routed',revision:'1'});
 const id=`inspection-recipe-${language}`;
 await publish('recipes',{...recipe,id,prompts:{system:{mode:'reference',reference:{id:prompt,revision:1}}}});
 const session=await request('createSession',{}, {data:{recipe:{id,revision:1},workspaceId:'work'}});
 const input='保留这段中文。';
 const run=await request('createRun',{sessionId:session.id},{headers:{'Idempotency-Key':`inspection-run-${language}`},data:{input}});
 await expect.poll(async()=>(await request('getRun',{runId:run.id})).state).toBe('completed');
 await publish('prompts',{id:prompt,revision:2,content:updated,variables:[]});
 const saved=await request('sessionSnapshot',{sessionId:session.id});
 assert.equal(saved.contextInputComposition.requestId,saved.contextMeasurement.requestId);
 assert.equal(saved.contextInputComposition.systemBytes,Buffer.byteLength(old));
 assert.equal(saved.contextInputComposition.messageBytes,Buffer.byteLength(input));
 assert.equal(saved.configSnapshot.prompts.system.content,old);
 await page.reload();
 await openModule(page,t('sessions'));
 await chooseSession(page,session.id);
 const inspection=page.locator('.configuration-snapshot');
 await inspectSession(page,'configuration');
 await expect(inspection).toContainText(`${id}@1`);
 await expect(inspection).toContainText('sessionRoute');
 await expect(inspection).toContainText(t('snapshotControlsScope'));
 await pick(page,inspection.getByLabel(t('snapshotScope')),run.id);
 await expect(inspection.locator('.frozen-prompt')).toContainText(`${prompt}@1`);
 await inspection.getByText(t('promptRendered'),{exact:true}).click();
 await expect(inspection.locator('.frozen-prompt pre')).toHaveText(old);
 await inspection.getByLabel(t('promptCompareRevision')).fill('2');
 await inspection.getByRole('button',{name:t('promptCompare'),exact:true}).click();
 await expect(inspection.locator('.prompt-line-removed')).toHaveText(`- ${old}`);
 await expect(inspection.locator('.prompt-line-added')).toHaveText(`+ ${updated}`);
 await expect(inspection.locator('.frozen-prompt details pre')).toHaveText(old);
 const contextPanel=page.locator('.context-measurement');
 await contextPanel.getByText(t('contextComposition'),{exact:true}).click();
 await expect(contextPanel.getByRole('meter')).toHaveAttribute('max',String(saved.contextMeasurement.effectiveContextTokens));
 await expect(contextPanel.locator('dd')).toHaveText([String(Buffer.byteLength(old)),String(Buffer.byteLength(input)),'0','0']);
 await page.screenshot({path:`${evidence}/session-inspection-${language}.png`,fullPage:true});
}
async function inspectAgentComposition({context,page,url,headers,t,language,evidence}) {
 const {request,publish}=fixtureConfig(context,url,headers);
 const ref=id=>({id,revision:1});
 const reader=`graph-reader-${language}`,reviewer=`graph-reviewer-${language}`,guide=`graph-guide-${language}`,prompt=`graph-prompt-${language}`;
 const budget={maxTurns:2,maxOutputTokens:128,timeoutSeconds:20,maxTokensPerTurn:32};
 const baseDefinition={tools:[],delegates:[],modelBinding:ref('brain-0'),prompt:{mode:'none'},budget};
 await publish('prompts',{...ref(prompt),content:'Agent inspection prompt',variables:[]});
 const readerDefinition={...baseDefinition,...ref(reader),modelBinding:ref('brain-1'),tools:['Read'],delegates:['review'],prompt:{mode:'reference',reference:ref(prompt)}};
 await publish('agents',readerDefinition);
 await publish('agents',{...baseDefinition,...ref(reviewer)});
 await publish('skills',{...ref(guide),description:'A fixture guide',content:'Follow this guide.'});
 const recipe=await request('getConfig',{kind:'recipes',configId:'routed',revision:'1'});
 const id=`graph-recipe-${language}`;
 await publish('recipes',{...recipe,id,permissions:{allowedTools:['Read'],requireApproval:['Read']},skillBindings:{guide:ref(guide)},agents:{bindings:{reader:ref(reader),review:ref(reviewer)},maxAgents:4,maxActiveExecutions:2,maxDepth:2,maxExecutions:6,maxInboxMessages:4,maxInboxBytes:2048,maxTranscriptBytes:4096}});
 const plain=await request('createSession',{}, {data:{recipe:ref('routed'),workspaceId:'work'}});
 const session=await request('createSession',{}, {data:{recipe:ref(id),workspaceId:'work'}});
 const run=await request('createRun',{sessionId:session.id},{headers:{'Idempotency-Key':`graph-run-${language}`},data:{input:'Show the frozen Agent map.'}});
 await expect.poll(async()=>(await request('getRun',{runId:run.id})).state).toBe('completed');
 await publish('agents',{...readerDefinition,revision:2,modelBinding:ref('brain-0'),delegates:[]});
 await page.reload();
 await openModule(page,t('sessions'));
 const inspection=page.locator('.configuration-snapshot');
 const graph=inspection.locator('.agent-graph');
 const openGraph=async sessionId=>{
   await chooseSession(page,sessionId);
   await inspectSession(page,'configuration');
   if(!await graph.evaluate(node=>node.open))await graph.locator(':scope > summary').click();
 };
 await openGraph(plain.id);
 await expect(graph.getByRole('button',{name:/Deferent/})).toHaveAttribute('aria-pressed','true');
 await expect(graph.locator('.agent-graph-roles')).toHaveCount(0);
 await openGraph(session.id);
 await expect(graph.locator('.agent-graph-roles li')).toHaveCount(2);
 assert.equal(await graph.locator('.agent-graph-roles').evaluate(node=>getComputedStyle(node,'::before').borderLeftStyle),'solid');
 const detail=graph.locator('.agent-graph-selection');
 await expect(detail.locator('summary').filter({hasText:'guide'})).toBeVisible();
 await pick(page,inspection.getByLabel(t('snapshotScope')),run.id);
 // Run selection creates a fresh map from the saved Run response.
 await graph.locator(':scope > summary').click();
 await graph.locator('.agent-graph-roles').getByRole('button',{name:new RegExp(`${reader}@1`)}).click();
 await expect(detail.locator('summary').filter({hasText:'brain-1@1'})).toBeVisible();
 await expect(detail.locator('summary').filter({hasText:'Read'})).toBeVisible();
 await expect(detail.locator('summary').filter({hasText:'guide'})).toHaveCount(0);
 await detail.locator('summary').filter({hasText:'system'}).click();
 await expect(detail).toContainText(`${prompt}@1`);
 await detail.locator('.agent-graph-delegates').getByRole('button',{name:'review',exact:true}).click();
 await expect(graph.locator('.agent-graph-roles').getByRole('button',{name:new RegExp(`${reviewer}@1`)})).toHaveAttribute('aria-pressed','true');
 await expect(detail.locator('summary').filter({hasText:'Read'})).toHaveCount(0);
 const viewport=page.viewportSize();
 await page.setViewportSize({...viewport,width:390});
 assert(await graph.evaluate(node=>node.scrollWidth<=node.clientWidth+1));
 await page.setViewportSize(viewport);
 await graph.locator('.agent-graph-roles').getByRole('button',{name:new RegExp(`${reader}@1`)}).click();
 await graph.screenshot({path:`${evidence}/agent-composition-${language}.png`});
}
const browser=await chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})}),reports=[];
try{for(const language of ['en','zh-Hans','la']){
 const t=translator(language),context=await browser.newContext({viewport:{width:language==='la'?640:1200,height:900}});
 await context.addInitScript(language=>localStorage.setItem('armillary.language',language),language);
 const auth=await context.request.post(url+apiRoute('browserLogin').path,{headers:{Authorization:`Bearer ${token}`,[PROTOCOL_HEADER]:PROTOCOL_VERSION}});assert(auth.ok());
 const {csrfToken}=await auth.json();
 const post=async(path,input)=>{const r=await context.request.post(url+tableRoute(GATEWAY_OPERATIONS.find(([subPath])=>subPath===path)).path,{headers:{[PROTOCOL_HEADER]:PROTOCOL_VERSION,'X-CSRF-Token':csrfToken},data:input});assert(r.ok(),`${path}: ${r.status()}`);return r.json();};
 const page=await context.newPage(),errors=[],external=[];
 page.on('pageerror',e=>errors.push(String(e)));page.on('request',r=>{if(!r.url().startsWith(url))external.push(r.url());});
 await page.goto(url);await openModule(page,t('gatewayTitle'));
 await chooseConfig(page,'account0 · 1');
 await expect(page.locator('.gateway-instance')).toContainText(t('gatewayReady'));
 await expect(page.locator('.gateway-instance')).toContainText(t('gatewayUnverified'));
 await expect(page.locator('.gateway-health')).toContainText(t('gatewayHealthWindow'));
 // Read real Host attempts; editable filters cannot change a next-page query.
 const views=page.locator('.gateway-views');
 await views.getByRole('button',{name:t('gatewayUsage'),exact:true}).click();
 const usage=page.locator('.gateway-usage');
 await usage.getByLabel(t('gatewayUsageLimit'),{exact:true}).fill('1');
 const usageRequests=[];
 page.on('request',r=>{if(r.url().endsWith('/gateway/usage/query'))usageRequests.push(r.postDataJSON());});
 await usage.getByRole('button',{name:t('gatewayUsageQuery'),exact:true}).click();
 await expect(usage.locator('.gateway-attempt')).toHaveCount(1);
 await usage.getByLabel(t('instance'),{exact:true}).fill('no-such-instance');
 await usage.getByRole('button',{name:new RegExp(t('gatewayNext'))}).click();
 await expect.poll(()=>usageRequests.length).toBe(2);
 assert.equal(usageRequests[1].instanceId,undefined);assert.equal(usageRequests[0].untilUnixMs,usageRequests[1].untilUnixMs);assert(usageRequests[1].afterSequence>0);
 await usage.getByRole('button',{name:t('gatewayUsageQuery'),exact:true}).click();
 await expect(usage).toContainText(t('gatewayUsageEmpty'));
 // A protocol-valid accounting fixture checks precision, unknown != zero, and
 // outstanding liabilities even when no reconciliation error is recorded.
 let fixture=JSON.parse(readFileSync(new URL('../testdata/gateway-usage.json',import.meta.url)));
 await page.route('**'+apiRoute('gatewayUsageQuery').path,route=>route.fulfill({status:200,contentType:'application/json',body:JSON.stringify(fixture)}));
 await usage.getByLabel(t('instance'),{exact:true}).fill('accountA');
 await usage.getByLabel(t('gatewayUsageStart'),{exact:true}).fill('2026-11-09T00:00');
 await usage.getByLabel(t('gatewayUsageEnd'),{exact:true}).fill('2026-11-10T00:00');
 await usage.getByRole('button',{name:t('gatewayUsageQuery'),exact:true}).click();
 await usage.locator('.gateway-attempt > summary').click();
 for(const value of ['9007199254740993.123456789','0.000000000123456789','0.000000000000000001',t('gatewayUsageUnresolved'),t('gatewayUsageReconciled'),t('gatewayUsageIncluded')])await expect(usage.locator('.gateway-attempt')).toContainText(value);
 assert((await usage.locator('.gateway-attempt').innerText()).includes(`output_tokens: ${t('gatewayMissing')}`));
 const candidates=usage.getByRole('table',{name:t('gatewayCandidates')});
 const rows=candidates.locator('tbody tr');
 await expect(rows).toHaveCount(4);
 await expect(rows.nth(0).getByRole('rowheader')).toHaveText('local-vllm-unavailable-during-the-recorded-attempt');
 await expect(rows.nth(0).getByRole('cell')).toHaveText([t('gatewayCandidateRejected'),t('gatewayRejectionCooldown')]);
 await expect(rows.nth(1).getByRole('rowheader')).toHaveText('primary');
 await expect(rows.nth(1).getByRole('cell')).toHaveText([t('gatewayCandidateSelected'),'—']);
 await expect(rows.nth(2).getByRole('rowheader')).toHaveText('reserve');
 await expect(rows.nth(2).getByRole('cell')).toHaveText([t('gatewayCandidateEligible'),'—']);
 await expect(rows.nth(3).getByRole('rowheader')).toHaveText('text-only');
 await expect(rows.nth(3).getByRole('cell')).toHaveText([t('gatewayCandidateRejected'),t('gatewayRejectionCapability')]);
 const viewport=page.viewportSize();
 await page.setViewportSize({...viewport,width:390});
 assert(await candidates.evaluate(table=>table.scrollWidth<=table.clientWidth+1));
 await page.setViewportSize(viewport);
 await page.screenshot({path:`${evidence}/gateway-usage-${language}.png`,fullPage:true});
 const {route: _route,policy: _policy,...direct}=fixture.items[0].attempt.decision;
 fixture.items[0].attempt.decision={...direct,candidates:[{candidateId:'primary',state:'selected'}]};
 fixture.items[0].attempt.decision.target.model='direct-model';
 await usage.getByRole('button',{name:t('gatewayUsageQuery'),exact:true}).click();
 await expect(usage.locator('.gateway-attempt > summary')).toContainText('direct-model');
 await expect(candidates).toHaveCount(0);
 await page.unroute('**'+apiRoute('gatewayUsageQuery').path);
 // Credential values never use the JSON editor or browser storage.
 const reference=`managed:browser-${language}`;
 await views.getByRole('button',{name:t('gatewayCredential'),exact:true}).click();
 const selector=page.locator('.gateway-lookup > form');
 await selector.locator('input').fill(reference);await selector.locator('button').click();
 const credentials=page.locator('.gateway-lookup > .gateway-credentials');
 await expect(credentials.locator('input[type=password]')).toBeVisible();
 const requests=[];let lose=true;
 await page.route('**'+apiRoute('gatewayCredentialsWrite').path,async route=>{
   requests.push(route.request().postDataJSON());if(lose){lose=false;await route.fetch();await route.abort();}else await route.continue();
 });
 const key=`browser-private-${language}`;
 await credentials.locator('input[type=password]').fill(key);await credentials.getByRole('button',{name:t('gatewaySecretSet'),exact:true}).click();
 await expect(credentials).toContainText(t('gatewayPending'));
 await expect(credentials.locator('input[type=password]')).toHaveValue('');
 assert(!(await page.evaluate(()=>JSON.stringify({local:{...localStorage},session:{...sessionStorage}}))).includes(key));
 assert(!(await page.locator('body').innerText()).includes(key));
 await credentials.locator('input[type=password]').fill(key);await credentials.getByRole('button',{name:t('retrySubmission'),exact:true}).click();
 await expect(page.locator('.toast.good').filter({hasText:t('gatewaySecretSuccess')})).toHaveCount(1);assert.deepEqual(requests[0],requests[1]);
 const state=await post('credentials/status',{secretRef:reference});assert.equal(state.revision,1);
 await page.unroute('**'+apiRoute('gatewayCredentialsWrite').path);
 await views.getByRole('button',{name:t('configuration'),exact:true}).click();
 // Retry a lost gateway publication with exactly its original conditional intent.
 await pick(page,page.locator('.gateway .config-navigation > label .select-trigger'),'policies');
 await page.getByRole('button',{name:t('configNew'),exact:true}).click();
 const policy={id:`browser-${language}`,revision:1,maximumLocality:'local',retry:{maxAttempts:1,allowFallback:false},maxQueueMs:30000,maxQueued:32};
 await editCode(page.locator('.gateway .code-editor:has(.config-raw)'),JSON.stringify(policy));
 const publications=[];lose=true;
 await page.route('**'+apiRoute('gatewayConfigurationsPublish').path,async route=>{
   publications.push(route.request().postDataJSON());if(lose){lose=false;await route.fetch();await route.abort();}else await route.continue();
 });
 await page.locator('.gateway .primary').click();await expect(page.locator('.gateway .config-raw')).toBeDisabled();
 await page.locator('.gateway').getByRole('button',{name:t('retrySubmission'),exact:true}).click();
 await expect(page.locator('.gateway .config-raw')).toBeEnabled();assert.deepEqual(publications[0],publications[1]);
 assert.equal(JSON.parse(await page.locator('.gateway .config-raw').inputValue()).revision,2);
 await page.unroute('**'+apiRoute('gatewayConfigurationsPublish').path);
 await editCode(page.locator('.gateway .code-editor:has(.config-raw)'),JSON.stringify({...JSON.parse(await page.locator('.gateway .config-raw').inputValue()),maxQueued:8},null,2));
 const original=await page.locator('.gateway .config-raw').inputValue();
 await post('configurations/publish',{operationId:`conflict-${language}`,expectedRevision:1,configuration:{kind:'policies',value:{...policy,revision:2,maxQueued:1}}});
 await page.locator('.gateway .primary').click();await expect(page.locator('.gateway .config-pending').getByRole('button',{name:t('rebaseDraft'),exact:true})).toBeVisible();
 await expect(page.locator('.gateway .config-raw')).toHaveValue(original);
 // The route selector changes only the primary mapping and publishes the exact revision.
 await pick(page,page.locator('.gateway .config-navigation > label .select-trigger'),'recipes');
 await chooseConfig(page,'routed ·');
 const routeSelect=page.locator('.gateway-recipe-route .select-trigger');
 await pick(page,routeSelect,'fixed');assert.equal(JSON.parse(await page.locator('.gateway .config-raw').inputValue()).modelRoutes,undefined);
 await pick(page,routeSelect,'sessionRoute');
 const routed=JSON.parse(await page.locator('.gateway .config-raw').inputValue());assert.deepEqual(routed.modelRoutes,[{modelBinding:{id:'brain-0',revision:1},route:{id:'sessionRoute',revision:1}}]);
 // Returning to the opened route leaves nothing to publish.
 await expect(page.locator('.gateway .primary')).toBeDisabled();
 if(process.env.GATEWAY_TEST_INSPECTION==='1'){
   await inspectConfiguration({context,page,url,headers:{[PROTOCOL_HEADER]:PROTOCOL_VERSION,'X-CSRF-Token':csrfToken},t,language,evidence});
 }
 if(process.env.GATEWAY_TEST_COMPOSITION==='1'){
   await inspectAgentComposition({context,page,url,headers:{[PROTOCOL_HEADER]:PROTOCOL_VERSION,'X-CSRF-Token':csrfToken},t,language,evidence});
 }
 assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1));
 await page.screenshot({path:`${evidence}/gateway-${language}.png`,fullPage:true});
 reports.push({language,credentialLostResponseRetry:true,noCredentialDrafts:true,conditionalPublication:true,conflictPreservesInput:true,offlineResources:true,sessionRouteSelection:true,usageFrozenPagination:true,usageUnknownAndExactDecimal:true,routeCandidateDetails:true,sessionInspection:process.env.GATEWAY_TEST_INSPECTION==='1',agentComposition:process.env.GATEWAY_TEST_COMPOSITION==='1',healthView:true});
 await context.close();
}}finally{await browser.close();}
writeFileSync(`${evidence}/gateway-browser.json`,JSON.stringify(reports,null,2)+'\n');console.log(JSON.stringify(reports,null,2));
