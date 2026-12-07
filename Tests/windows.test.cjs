const test=require("node:test");
const assert=require("node:assert/strict");
const fs=require("node:fs"),vm=require("node:vm");
const context=vm.createContext({setTimeout:()=>0,window:{__TAURI__:{core:{invoke(){}}}},document:{getElementById(){return {}}}});
const source=fs.readFileSync("web/app.js","utf8").split('root.addEventListener("mouseenter"')[0];
vm.runInContext(source,context);
const evalJS=s=>vm.runInContext(s,context);
test("approval takes precedence over running",()=>assert.equal(evalJS('phase({hasPendingApprovals:true,session:{status:"running"}})'),"Needs approval"));
test("running and completed phases",()=>{assert.equal(evalJS('phase({latestTurn:{state:"running"}})'),"Working");assert.equal(evalJS('phase({latestTurn:{state:"completed"}})'),"Done");});
test("protocol 2 shell states normalize without changing legacy threads",()=>{assert.equal(evalJS('phase(normalizeThread({status:"running"},2))'),"Working");assert.equal(evalJS('phase(normalizeThread({status:"starting"},2))'),"Starting");assert.equal(evalJS('phase(normalizeThread({status:"failed"},2))'),"Failed");assert.equal(evalJS('phase(normalizeThread({status:"completed"},2))'),"Done");assert.equal(evalJS('phase(normalizeThread({status:"waiting",pendingRuntimeRequest:{kind:"user_input"}},2))'),"Needs input");assert.equal(evalJS('phase(normalizeThread({latestTurn:{state:"running"}},undefined))'),"Working");});
test("v2 detail displays current run tools, plans and only pending requests",()=>{
 const result=evalJS('normalizeDetail({projection:{turnItems:[{id:"old",runId:"old",type:"command_execution",status:"completed",input:"old"},{id:"cmd",runId:"run",ordinal:1,type:"command_execution",status:"running",input:"git status"},{id:"todo",runId:"run",ordinal:2,type:"todo_list",steps:[{text:"Build",status:"running"}]},{id:"approved",runId:"run",ordinal:3,type:"approval_request",requestId:"resolved"},{id:"ask",runId:"run",ordinal:4,type:"user_input_request",requestId:"pending",questions:[{id:"q",question:"Continue?"}]}],runtimeRequests:[{id:"resolved",status:"resolved"},{id:"pending",status:"pending"}]}},{id:"local:t",protocolV2:true,latestTurn:{turnId:"run"}})');
 assert.equal(result.activities.length,3);assert.equal(result.activities[0].payload.detail,"git status");assert.equal(result.activities[1].payload.plan[0].status,"inProgress");assert.equal(result.activities[2].payload.requestId,"pending");
});
test("v2 approval and legacy activity detail",()=>{assert.equal(evalJS('phase(normalizeThread({status:"waiting",pendingRuntimeRequest:{kind:"permission"}},2))'),"Needs approval");assert.equal(evalJS('normalizeDetail({thread:{activities:[{id:"a"}]}},{id:"x"}).activities[0].id'),"a");});
test("resolved prompts disappear",()=>assert.equal(evalJS('prompts({activities:[{kind:"approval.requested",sequence:1,payload:{requestId:"a"}},{kind:"approval.resolved",sequence:2,payload:{requestId:"a"}}]}).length'),0));
test("historical completed threads are not pinned",()=>{assert.equal(evalJS('updateShell({threads:[{id:"old",latestTurn:{state:"completed"}}]});active().length'),0);});
test("new completion stays pinned",()=>{assert.equal(evalJS('updateShell({threads:[{id:"new",latestTurn:{state:"running"}}]});updateShell({threads:[{id:"new",latestTurn:{state:"completed"}}]});active().length'),1);});

test("duplicate server-local IDs stay isolated",()=>assert.equal(evalJS('combine([{id:"a",descriptor:{environmentId:"one"},shell:{threads:[{id:"same",projectId:"p"}]}},{id:"b",descriptor:{environmentId:"two"},shell:{threads:[{id:"same",projectId:"p"}]}}]).threads.map(t=>t.id).join(",")'),"a:same,b:same"));
test("duplicate access paths are not shown twice",()=>assert.equal(evalJS('combine([{id:"local",descriptor:{environmentId:"one"},shell:{threads:[{id:"same",projectId:"p"}]}},{id:"remote",descriptor:{environmentId:"one"},shell:{threads:[{id:"same",projectId:"p"}]}}]).threads.length'),1));
test("tool start and completion fold into one row",()=>assert.equal(evalJS('recentActivity({activities:[{kind:"tool.started",summary:"Command started",sequence:1,payload:{itemType:"command_execution",detail:"git status"}},{kind:"tool.completed",summary:"Command completed",sequence:2,payload:{itemType:"command_execution",detail:"git status"}}]},5).map(x=>x.label+":"+x.done).join(",")'),"Command:true"));
test("stale approval response removes prompt",()=>assert.equal(evalJS('prompts({activities:[{kind:"approval.requested",sequence:1,payload:{requestId:"a"}},{kind:"provider.approval.respond.failed",sequence:2,payload:{requestId:"a",detail:"already resolved"}}]}).length'),0));
