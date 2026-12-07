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
test("resolved prompts disappear",()=>assert.equal(evalJS('prompts({activities:[{kind:"approval.requested",sequence:1,payload:{requestId:"a"}},{kind:"approval.resolved",sequence:2,payload:{requestId:"a"}}]}).length'),0));
test("historical completed threads are not pinned",()=>{assert.equal(evalJS('updateShell({threads:[{id:"old",latestTurn:{state:"completed"}}]});active().length'),0);});
test("new completion stays pinned",()=>{assert.equal(evalJS('updateShell({threads:[{id:"new",latestTurn:{state:"running"}}]});updateShell({threads:[{id:"new",latestTurn:{state:"completed"}}]});active().length'),1);});

test("duplicate server-local IDs stay isolated",()=>assert.equal(evalJS('combine([{id:"a",descriptor:{environmentId:"one"},shell:{threads:[{id:"same",projectId:"p"}]}},{id:"b",descriptor:{environmentId:"two"},shell:{threads:[{id:"same",projectId:"p"}]}}]).threads.map(t=>t.id).join(",")'),"a:same,b:same"));
test("duplicate access paths are not shown twice",()=>assert.equal(evalJS('combine([{id:"local",descriptor:{environmentId:"one"},shell:{threads:[{id:"same",projectId:"p"}]}},{id:"remote",descriptor:{environmentId:"one"},shell:{threads:[{id:"same",projectId:"p"}]}}]).threads.length'),1));
test("tool start and completion fold into one row",()=>assert.equal(evalJS('recentActivity({activities:[{kind:"tool.started",summary:"Command started",sequence:1,payload:{itemType:"command_execution",detail:"git status"}},{kind:"tool.completed",summary:"Command completed",sequence:2,payload:{itemType:"command_execution",detail:"git status"}}]},5).map(x=>x.label+":"+x.done).join(",")'),"Command:true"));
test("stale approval response removes prompt",()=>assert.equal(evalJS('prompts({activities:[{kind:"approval.requested",sequence:1,payload:{requestId:"a"}},{kind:"provider.approval.respond.failed",sequence:2,payload:{requestId:"a",detail:"already resolved"}}]}).length'),0));
