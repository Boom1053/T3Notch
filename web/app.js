"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = id => document.getElementById(id);
const root = $("notch"), body = $("expanded"), content = $("content");
const defaults={expandOnAttention:true,soundOnAttention:true,keepFinishedUntilReviewed:true,celebrateMilestones:true,confetti:true,watchMerges:true,askForgeForMerges:true,activityRows:5,taskRows:5,displayName:"",openInDesktopApp:true,automaticUpdates:true,automaticDownload:true,includePrereleases:false};
let prefs={...defaults};try{const saved=JSON.parse(localStorage.getItem("settings")||"{}");prefs={...defaults,...saved};}catch{}
const state = {demo:null,update:{status:"unchecked"},updateBusy:false,localConnected:false,profiles:[],displays:[],startup:false,lastAttention:"",milestone:null,lastPlan:null,localError:"",machineErrors:[], connected:false, descriptor:null, shell:null, detail:null, focused:null, hover:false, force:false, busy:false, promptBusy:false, reviewed:new Set(), seenActive:new Set(), completed:new Set(), error:"", lastRender:"", settings:false };
function el(tag, text, cls) { const e=document.createElement(tag);if(text!==undefined)e.textContent=String(text);if(cls)e.className=cls;return e; }
function append(parent,...children){parent.append(...children.filter(Boolean));return parent;}
function provider(t){const v=[t?.modelSelection?.instanceId,t?.session?.providerName,t?.modelSelection?.provider,t?.modelSelection?.model].filter(Boolean).join(" ").toLowerCase();return /claude|anthropic/.test(v)?"claude":/cursor/.test(v)?"cursor":/opencode/.test(v)?"opencode":/grok|\bxai/.test(v)?"grok":/codex|openai|gpt/.test(v)?"codex":"";}
const providerNames={codex:"Codex",claude:"Claude",cursor:"Cursor",opencode:"OpenCode",grok:"Grok"};
function modelName(t){return t?.modelSelection?.model||providerNames[provider(t)]||"Agent";}
function providerMark(t,size=13){const logo=window.providerLogos?.[provider(t)];if(!logo){const icon=glyph("agent",size);icon.classList.add("provider-fallback");return icon;}const ns="http://www.w3.org/2000/svg";const svg=document.createElementNS(ns,"svg");svg.setAttribute("viewBox",logo.viewBox);svg.setAttribute("width",size);svg.setAttribute("height",size);svg.setAttribute("fill","currentColor");svg.classList.add("provider-icon","provider-"+provider(t));for(const p of logo.paths){const path=document.createElementNS(ns,"path");path.setAttribute("d",p.d);path.setAttribute("fill-rule",p.rule||"nonzero");if(p.opacity!=null)path.setAttribute("opacity",p.opacity);svg.append(path);}return svg;}
function normalizeThread(t,schemaVersion){
 if(schemaVersion!==2)return t;
 const runStatus=t.activityRunStatus||t.status;
 const status=["preparing","queued","starting"].includes(runStatus)?"starting":["running","waiting"].includes(runStatus)?"running":runStatus==="failed"?"error":["completed","interrupted","cancelled","rolled_back","idle"].includes(runStatus)?"completed":null;
 return {...t,protocolV2:true,session:{status:status==="completed"?"idle":status},latestTurn:{turnId:t.activeRunId||t.latestRunId,requestedAt:t.latestRunRequestedAt,startedAt:t.activityRunStartedAt||t.latestRunStartedAt,completedAt:t.latestRunCompletedAt,state:status},hasPendingUserInput:t.pendingRuntimeRequest?.kind==="user_input",hasPendingApprovals:["command","file-read","file-change","mcp-elicitation","permission"].includes(t.pendingRuntimeRequest?.kind)};
}
function normalizeDetail(d,t){
 if(!t.protocolV2)return {...d.thread,id:t.id};
 const projection=d?.projection||{},runId=t.latestTurn?.turnId;
 const rows=projection.turnItems||[],activities=[];
 const attempts=new Set((projection.attempts||[]).filter(a=>a.runId===runId).map(a=>a.id));
 const usage=(projection.providerTurns||[]).filter(a=>attempts.has(a.runAttemptId)&&Number.isFinite(a.tokenUsage?.usedTokens)).sort((a,b)=>Date.parse(a.tokenUsage.updatedAt)-Date.parse(b.tokenUsage.updatedAt)).at(-1)?.tokenUsage||projection.providerThreads?.find(a=>a.id===projection.thread?.activeProviderThreadId)?.contextUsage;
 if(usage)activities.push({id:"context:"+runId,kind:"context-window.updated",turnId:runId,sequence:Number.MAX_SAFE_INTEGER-1,payload:{usedTokens:usage.usedTokens,maxTokens:usage.maxTokens}});
 const pending=new Map((projection.runtimeRequests||[]).filter(r=>r.status==="pending").map(r=>[r.id,r]));
 const labels={command_execution:"Command",file_change:"File change",file_search:"File search",web_search:"Web search",dynamic_tool:"Tool",subagent:"Subagent"};
 for(const item of rows){
  if(!item)continue;
  const pendingItem=(item.type==="approval_request"||item.type==="user_input_request")&&pending.has(item.requestId);
  if(item.runId!==runId&&!pendingItem)continue;
  const base={id:item.id,sequence:item.ordinal,createdAt:item.updatedAt,turnId:item.runId};
  if(labels[item.type]){
   const terminal=["completed","failed","cancelled","interrupted"].includes(item.status);
   const raw=item.type==="command_execution"?item.input:item.type==="file_change"?item.fileName:item.type==="file_search"?item.pattern:item.type==="web_search"?(item.patterns||[]).join(", "):item.type==="dynamic_tool"?item.toolName:item.title;
   activities.push({...base,kind:terminal?"tool.completed":"tool.started",tone:"tool",summary:item.title||labels[item.type],payload:{itemType:item.type,detail:typeof raw==="string"?raw.slice(0,240):"",outcome:item.status}});
  }else if(item.type==="todo_list"){
   activities.push({...base,kind:"turn.plan.updated",payload:{plan:(item.steps||[]).map(s=>({step:s.text,status:s.status==="running"?"inProgress":s.status}))}});
  }else if((item.type==="approval_request"||item.type==="user_input_request")&&pending.has(item.requestId)){
   activities.push({...base,kind:item.type==="approval_request"?"approval.requested":"user-input.requested",payload:{requestId:item.requestId,requestKind:item.requestKind,detail:item.prompt||item.reason,questions:item.questions||[],options:item.options||[],externalOnly:pending.get(item.requestId)?.responseCapability?.type!=="live"&&!!pending.get(item.requestId)?.responseCapability}});
  }
 }
 const plan=(projection.plans||[]).filter(p=>p.runId===runId&&p.kind==="todo_list"&&p.status!=="superseded"&&Array.isArray(p.steps)).at(-1);
 if(plan&&!activities.some(a=>a.kind==="turn.plan.updated"))activities.push({id:plan.id,kind:"turn.plan.updated",turnId:runId,sequence:Number.MAX_SAFE_INTEGER,payload:{plan:plan.steps.map(s=>({step:s.text,status:s.status==="running"?"inProgress":s.status}))}});
 return {id:t.id,activities};
}
function phase(t) {
 if(t.hasPendingApprovals)return "Needs approval";
 if(t.hasPendingUserInput)return "Needs input";
 if(t.session?.status==="error"||t.latestTurn?.state==="error")return "Failed";
 if(t.session?.status==="starting")return "Starting";
 if(t.session?.status==="running"||t.latestTurn?.state==="running")return "Working";
 if(t.latestTurn?.state==="completed"||(t.latestTurn?.state==="interrupted"&&t.latestTurn?.completedAt)||["ready","idle","stopped"].includes(t.session?.status))return "Done";
 return null;
}
const reviewLimit=400;
try{const saved=JSON.parse(localStorage.getItem("reviewed-completions")||"[]");if(Array.isArray(saved))state.reviewed=new Set(saved.filter(x=>typeof x==="string").slice(-reviewLimit));}catch{}
function completionKey(t){return JSON.stringify([t.environmentId||t.machineId||"local",t.rawId||t.id,t.latestTurn?.turnId||t.latestTurn?.completedAt||"idle"]);}
function markReviewed(t){state.reviewed.add(completionKey(t));if(!state.demo){state.reviewed=new Set([...state.reviewed].slice(-reviewLimit));try{localStorage.setItem("reviewed-completions",JSON.stringify([...state.reviewed]));}catch{}}}
const phasePriority={"Needs approval":50,"Needs input":40,"Failed":30,"Working":20,"Starting":10,"Done":5};
function active(){return (state.shell?.threads||[]).filter(t=>!t.archivedAt&&!t.settledAt&&!t.deletedAt&&phase(t)&&(phase(t)!=="Done"||(prefs.keepFinishedUntilReviewed&&(t.latestTurn?.turnId||t.latestTurn?.completedAt||state.completed.has(t.id))&&!state.reviewed.has(completionKey(t))))).sort((a,b)=>(phasePriority[phase(b)]||0)-(phasePriority[phase(a)]||0));}
function updateShell(s){
 const previous=state.shell?.threads?.find(t=>t.id===state.focused),incoming=s.threads?.find(t=>t.id===state.focused);
 if(previous&&incoming&&(previous.machineId!==incoming.machineId||previous.latestTurn?.turnId!==incoming.latestTurn?.turnId))state.detail=null;
 state.shell=s;
 for(const t of s.threads||[]){const p=phase(t);if(t.stale)continue;if(p&&p!=="Done"){state.seenActive.add(t.id);state.completed.delete(t.id);}else if(p==="Done"&&state.seenActive.has(t.id)){state.completed.add(t.id);state.seenActive.delete(t.id);if(prefs.celebrateMilestones)celebrate("Turn complete",t.title);}}
 const rows=active();const priority=rows.find(t=>!t.stale&&(t.hasPendingApprovals||t.hasPendingUserInput));
 if(priority && !rows.some(t=>t.id===state.focused&&(t.hasPendingApprovals||t.hasPendingUserInput)))state.focused=priority.id;
 if(!rows.some(t=>t.id===state.focused))state.focused=rows[0]?.id||null;
 if(state.detail?.id!==state.focused)state.detail=null;
}
function celebrate(title,subtitle){const merge=title==="Branch merged",duration=merge?4500:2600;state.milestone={title,subtitle,merge,until:Date.now()+duration};setTimeout(()=>{if(state.milestone?.until<=Date.now()){state.milestone=null;render(true);}},duration+100);}
function elapsed(t){const a=Date.parse(t?.latestTurn?.startedAt||t?.latestTurn?.requestedAt);if(!Number.isFinite(a))return "";const b=Date.parse(t?.latestTurn?.completedAt);const n=Math.max(0,Math.floor(((Number.isFinite(b)?b:Date.now())-a)/1000));return Math.floor(n/60)+":"+String(n%60).padStart(2,"0");}
function timingLabel(t){
 const p=phase(t),a=Date.parse(t?.latestTurn?.startedAt||t?.latestTurn?.requestedAt);
 if(!Number.isFinite(a))return p||"";
 const time=new Date(a).toLocaleTimeString([],{hour:"2-digit",minute:"2-digit"});
 const duration=elapsed(t),suffix=duration?" \u00b7 "+duration:"";
 if(p==="Failed")return "Failed after "+(duration||"—");
 if(p==="Done"){const b=Date.parse(t.latestTurn?.completedAt);return "Finished at "+(Number.isFinite(b)?new Date(b).toLocaleTimeString([],{hour:"2-digit",minute:"2-digit"}):time)+suffix;}
 return (p==="Needs approval"||p==="Needs input"?"Waiting since ":"Working since ")+time+suffix;
}
function recentActivity(d,limit){const rows=[];for(const a of activities(d)){if(a.kind==="tool.updated"||!(a.kind.startsWith("tool.")||a.tone==="tool"))continue;const p=a.payload||{},label=(a.summary||"").trim().replace(/ (started|completed|complete)$/i,"");if(!label)continue;const kind=p.itemType||label.toLowerCase().split(":")[0];let detail=(p.detail||"").trim().replace(/\s+/g," ");const changes=p.data?.item?.changes||[];if(!detail&&changes.length)detail=changes[0].path+(changes.length>1?" +"+(changes.length-1):"");const done=a.kind==="tool.completed";let ix=done?rows.findLastIndex(r=>!r.done&&r.kind===kind&&(!detail||!r.detail||r.detail===detail)):-1;const prior=ix>=0?rows.splice(ix,1)[0]:null;rows.push({label,detail:detail||prior?.detail||"",kind,done});}return rows.slice(-limit);}
function activities(d){return [...(d?.activities||[])].sort((a,b)=>(a.sequence!=null&&b.sequence!=null?a.sequence-b.sequence:0)||Date.parse(a.createdAt)-Date.parse(b.createdAt)||((a.kind.endsWith(".requested")||a.kind.endsWith(".started"))?0:1)-((b.kind.endsWith(".requested")||b.kind.endsWith(".started"))?0:1));}
function prompts(d){const m=new Map();for(const a of activities(d)){const p=a.payload||{},id=p.requestId;if(!id)continue;if(a.kind==="approval.requested"||a.kind==="user-input.requested")m.set(id,{kind:a.kind,id,p});if(a.kind==="approval.resolved"||a.kind==="user-input.resolved"||(/provider\.(approval|user-input)\.respond\.failed/.test(a.kind)&&/not found|already resolved|no longer pending|unknown request/i.test(p.detail||"")))m.delete(id);}return [...m.values()];}
function btn(label,fn,primary=false){const b=el("button",label,"action"+(primary?" primary":""));b.type="button";b.addEventListener("click",fn);return b;}
const glyphPaths={agent:'<path d="M4 4h16v16H4z" fill="none" stroke="currentColor" stroke-width="2" rx="3"/><path d="m8 9 3 3-3 3m5 0h3" stroke="currentColor" stroke-width="2" fill="none"/>',command:'<rect x="2" y="4" width="20" height="16" rx="3" fill="currentColor"/><path d="m6 9 3 3-3 3m6 0h5" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round"/>',edit:'<path d="m4 16 11-11 4 4L8 20l-5 1zM16 4l2-2 4 4-2 2z" fill="currentColor"/>',search:'<circle cx="10" cy="10" r="6" fill="none" stroke="currentColor" stroke-width="3"/><path d="m15 15 6 6" stroke="currentColor" stroke-width="3" stroke-linecap="round"/>',tool:'<path d="M9 3h3a3 3 0 1 1 6 0h3v7a3 3 0 1 0 0 6v5h-7a3 3 0 1 0-6 0H3v-7a3 3 0 1 0 0-6V3z" fill="currentColor"/>',image:'<rect x="2" y="3" width="20" height="18" rx="3" fill="currentColor"/><circle cx="8" cy="9" r="2" fill="#000"/><path d="m4 18 5-5 3 3 4-6 4 8z" fill="#000"/>',pending:'<circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="2" fill="none"/>',running:'<circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="2.5" stroke-dasharray="1 4" stroke-linecap="round" fill="none"/>',done:'<circle cx="12" cy="12" r="11" fill="currentColor"/><path d="m6 12 4 4 8-8" fill="none" stroke="#000" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"/>',machine:'<rect x="3" y="3" width="18" height="13" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M8 20h8m-4-4v4" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>',clock:'<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2"/><path d="M12 6v6l4 3" stroke="currentColor" stroke-width="2" stroke-linecap="round" fill="none"/>',branch:'<path d="M6 5v14M6 13q12 0 12-8" stroke="currentColor" stroke-width="2" fill="none"/><circle cx="6" cy="4" r="2.5" fill="currentColor"/><circle cx="6" cy="20" r="2.5" fill="currentColor"/><circle cx="18" cy="4" r="2.5" fill="currentColor"/>',merge:'<path d="M5 4v16m14-16v4q0 6-14 6" stroke="currentColor" stroke-width="2.5" fill="none"/><circle cx="5" cy="4" r="2.8" fill="currentColor"/><circle cx="5" cy="20" r="2.8" fill="currentColor"/><circle cx="19" cy="4" r="2.8" fill="currentColor"/>',offline:'<path d="M3 8a14 14 0 0 1 18 0M6 12a9 9 0 0 1 12 0m-9 4a4 4 0 0 1 6 0M3 3l18 18" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round"/>',demo:'<path d="M5 3v18l15-9z" fill="currentColor"/>'};
function glyph(name,size=11){const ns="http://www.w3.org/2000/svg",svg=document.createElementNS(ns,"svg");svg.setAttribute("viewBox","0 0 24 24");svg.setAttribute("width",size);svg.setAttribute("height",size);svg.setAttribute("aria-hidden","true");svg.classList.add("glyph");svg.innerHTML=glyphPaths[name]||glyphPaths.agent;return svg;}
function line(text,mark,cls=""){return append(el("div",undefined,"line "+cls),append(el("span",undefined,"mark"),glyph(mark,10)),el("span",text,"line-text"));}
function activityRow(a){
 const symbols={command_execution:"command",command:"command",file_change:"edit",file_search:"search",web_search:"search",dynamic_tool:"tool",subagent:"tool",image:"image"};
 const row=el("div",undefined,"activity-line "+(a.done?"done":"inProgress"));
 const detail=el("span",a.detail||"","activity-detail");detail.title=a.detail||"";
 return append(row,append(el("span",undefined,"activity-icon"),glyph(symbols[a.kind]||"tool",10)),el("span",a.label,"activity-label"),detail);
}
const taskStates=new Map();
function taskRow(step,t){
 const key=JSON.stringify([t.id,t.latestTurn?.turnId,step.step]),previous=taskStates.get(key);
 taskStates.set(key,step.status);
 const row=line(step.step,step.status==="completed"?"done":step.status==="inProgress"?"running":"pending","task-row "+(step.status==="completed"?"done":step.status));
 row.dataset.visualKey="task:"+key;if(previous&&previous!=="completed"&&step.status==="completed")row.classList.add("just-completed");
 return row;
}
function contextGauge(ctx){
 const value=ctx.maxTokens>0?Math.min(100,Math.max(0,100*ctx.usedTokens/ctx.maxTokens)):null;
 const node=el("span",undefined,"context-gauge");const ring=el("span",undefined,"context-ring");
 ring.style.setProperty("--progress",Math.max(8,value??0)+"%");
 node.title=ctx.usedTokens+" used tokens"+(ctx.maxTokens?" / "+ctx.maxTokens:"");
 return append(node,ring,el("span",value===null?String(ctx.usedTokens):Math.round(value)+"%"));
}
async function perform(action,extra,targetId=state.focused){if(state.demo){advanceDemo();return true;}if(state.promptBusy)return false;const t=active().find(x=>x.id===targetId);if(!t||t.stale)return false;state.promptBusy=true;render(true);let ok=false;try{await invoke("dispatch",{threadId:t.rawId||t.id,machineId:t.machineId||"local",protocolV2:!!t.protocolV2,action,...extra});state.error="";ok=true;await poll(true);}catch(e){state.error=String(e);}finally{state.promptBusy=false;render(true);}return ok;}
const promptDrafts=new Map(),answeredSlides=new Set();
let promptSelection="",lastPromptSlide="";
function promptSlides(pending,threadId){
 return pending.flatMap(p=>{
  const key=JSON.stringify([threadId,p.id]);
  if(p.kind==="approval.requested"||p.p.externalOnly||!p.p.questions?.length)return [{p,key,id:key}];
  return p.p.questions.map(q=>({p,q,key,id:JSON.stringify([threadId,p.id,q.id])}));
 });
}
function questionAnswer(q,values){
 const v=[...new Set(values.filter(x=>typeof x==="string"&&x.trim()).map(x=>x.trim()))];
 if(!v.length)return q.required===false?{valid:true,value:q.multiSelect?[]:""}:{valid:false};
 if(q.multiSelect&&v.length<(q.minSelections||1))return {valid:false};
 return {valid:true,value:q.multiSelect?v:v.at(-1)};
}
function promptCarousel(pending){
 const wrap=el("div",undefined,"prompt-carousel"),t=active().find(x=>x.id===state.focused),slides=promptSlides(pending,t?.id);
 let index=slides.findIndex(s=>s.id===promptSelection);if(index<0)index=slides.findIndex(s=>!answeredSlides.has(s.id));if(index<0)index=0;
 const slide=slides[index],changed=slide.id!==lastPromptSlide;lastPromptSlide=slide.id;const nav=el("div",undefined,"row spread prompt-navigation"),dots=el("div",undefined,"prompt-dots");
 slides.forEach((item,i)=>{const b=btn("",()=>{promptSelection=item.id;render(true);});b.className="prompt-dot"+(i===index?" selected":i<index?" answered":"");b.title="Request "+(i+1);b.setAttribute("aria-label",b.title);dots.append(b);});
 append(nav,el("span",(index+1)+" of "+slides.length,"subtle"),dots,index>0?btn("Back",()=>{promptSelection=slides[index-1].id;render(true);}):null);
 wrap.append(nav);
 if(!slide.q){const card=promptBox(slide.p,slide.key);if(changed)card.classList.add("slide-enter");wrap.append(card);return wrap;}
 const q=slide.q,draft=promptDrafts.get(slide.key)||Object.create(null),box=el("div",undefined,"box prompt"+(changed?" slide-enter":""));
 addQuestion(box,slide,q,draft,slides,index);
 wrap.append(box);return wrap;
}
function addQuestion(box,slide,q,draft,slides,index){
 append(box,el("h3",q.header||"NEEDS INPUT"),el("p",q.question||""));
 const fields=[],saved=draft[q.id]??q.initialAnswer;
 for(const o of q.options||[]){
  const input=el("input");input.type=q.multiSelect?"checkbox":"radio";input.name="answer";input.value=o.value??o.label;
  input.checked=Array.isArray(saved)?saved.includes(input.value):saved===input.value;fields.push(input);
  const label=el("label",undefined,"question-option");append(label,input,append(el("div"),el("strong",o.label),o.description?el("p",o.description,"subtle"):null));box.append(label);
 }
 if(!fields.length||q.allowCustomAnswer){const input=el("input");input.type="text";input.placeholder="Your answer";if(typeof saved==="string"&&!fields.some(f=>f.value===saved))input.value=saved;fields.push(input);box.append(input);}
 const read=()=>questionAnswer(q,fields.filter(f=>f.type==="text"||f.checked).map(f=>f.value));
 const remember=()=>{const result=read();if(result.valid)draft[q.id]=result.value;else delete draft[q.id];answeredSlides.delete(slide.id);promptDrafts.set(slide.key,draft);advance.disabled=state.promptBusy||!result.valid;};
 for(const f of fields){f.addEventListener("input",remember);f.addEventListener("change",remember);}
 const advance=btn(index===slides.length-1?"Submit":"Next",async()=>{const result=read();if(!result.valid){error.textContent="Choose an answer before continuing.";return;}draft[q.id]=result.value;promptDrafts.set(slide.key,draft);answeredSlides.add(slide.id);
  const all=(slide.p.p.questions||[]).every(question=>Object.hasOwn(draft,question.id)&&answeredSlides.has(JSON.stringify([JSON.parse(slide.key)[0],slide.p.id,question.id])));
  if(all){const answers=Object.fromEntries(slide.p.p.questions.map(question=>[question.id,draft[question.id]]));if(await perform("input",{requestId:slide.p.id,answers},JSON.parse(slide.key)[0])){promptDrafts.delete(slide.key);for(const s of slides.filter(s=>s.key===slide.key))answeredSlides.delete(s.id);promptSelection="";}else{answeredSlides.delete(slide.id);}}
  else{const next=slides.find(s=>s.key===slide.key&&!answeredSlides.has(s.id));promptSelection=next?.id||slides[index+1]?.id||"";render(true);}
 },true);advance.disabled=state.promptBusy||!read().valid;const error=el("p","","subtle");append(box,error,advance);
}
function promptBox(p,draftKey=""){
 const box=el("div",undefined,"box prompt");box.append(el("h3",p.kind==="approval.requested"?"Approval \u00b7 "+(p.p.requestKind||"Request"):"Needs input"));if(p.p.externalOnly){box.append(el("p","This request must be answered in T3 Code."));return box;}const draft=promptDrafts.get(draftKey)||{};
 if(p.kind==="approval.requested"){
  box.append(el("p",p.p.detail||p.p.requestKind||"Approval requested","approval-detail"));
  const buttons=el("div",undefined,"buttons");for(const [label,decision] of (p.p.options?.length?p.p.options.map(o=>[o.label,o.decision]):[["Allow","accept"],["Allow for session","acceptForSession"],["Deny","decline"],["Cancel","cancel"]])){const b=btn(label,()=>perform("approval",{requestId:p.id,decision},draftKey?JSON.parse(draftKey)[0]:state.focused),decision==="accept");b.disabled=state.promptBusy;buttons.append(b);}box.append(buttons);
 }else{
  const form=el("form");const fields=[];for(const q of p.p.questions||[]){const group=el("fieldset");group.append(el("legend",q.header||q.question||"Question"),el("p",q.question||""));const opts=[];
   for(const o of q.options||[]){const input=el("input");input.type=q.multiSelect?"checkbox":"radio";input.name=q.id;input.value=o.value??o.label;input.checked=Array.isArray(draft[q.id])?draft[q.id].includes(input.value):draft[q.id]===input.value;opts.push(input);group.append(append(el("label"),input,el("span",o.label+(o.description?" · "+o.description:""))));}
   if(!opts.length||q.allowCustomAnswer){const input=el("input");input.type="text";input.placeholder="Your answer";const v=draft[q.id]??q.initialAnswer;if(typeof v==="string"&&!opts.some(i=>i.value===v))input.value=v;opts.push(input);group.append(input);}const remember=()=>{const selected=opts.filter(i=>i.type==="text"?i.value.trim():i.checked).map(i=>i.value);draft[q.id]=q.multiSelect?selected:selected.at(-1)||"";promptDrafts.set(draftKey,draft);};opts.forEach(i=>{i.addEventListener("input",remember);i.addEventListener("change",remember);});fields.push([q,opts]);form.append(group);
  }
  const submit=btn("Submit",()=>{const answers={};for(const [q,opts] of fields){const v=opts.filter(i=>i.type==="text"||i.checked).map(i=>i.value).filter(Boolean);if(!v.length){if(q.required!==false)return;continue;}if(q.multiSelect&&v.length<(q.minSelections||1))return;answers[q.id]=q.multiSelect?v:v.at(-1);}perform("input",{requestId:p.id,answers});},true);form.append(submit);box.append(form);
 }return box;
}
function notchWidth(count,expanded){return expanded?Math.max(470,Math.min(count,3)*152+(Math.max(1,Math.min(count,3))-1)*7+32)+28:436;}
let lastCelebration=0;
function showConfetti(){root.querySelector(".confetti")?.remove();const c=el("div",undefined,"confetti");c.style.setProperty("--fall",Math.max(32,body.scrollHeight)+"px");for(let n=0;n<18;n++){const p=el("i");p.style.left=(4+Math.random()*92)+"%";p.style.width=(2.5+Math.random()*2)+"px";p.style.height=(4+Math.random()*4)+"px";p.style.background=["#a88cff","#ffffffd9","#a88cff99","#00c7e5"][n%4];p.style.setProperty("--drift",(-26+Math.random()*52)+"px");p.style.setProperty("--spin",(180+Math.random()*340)+"deg");p.style.animationDelay=(Math.random()*.35)+"s";c.append(p);}root.append(c);setTimeout(()=>c.remove(),1900);}
function cardStatus(t){return t.stale?"Stale":phase(t)||"";}
function captureVisualPositions(){return new Map([...content.querySelectorAll("[data-visual-key]")].map(n=>[n.dataset.visualKey,n.getBoundingClientRect()]));}
function animateVisualPositions(before){if(window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches)return;for(const node of content.querySelectorAll("[data-visual-key]")){const old=before.get(node.dataset.visualKey),now=node.getBoundingClientRect();if(!old){if(node.classList.contains("card"))node.animate([{opacity:0,transform:"scale(.96)"},{opacity:1,transform:"none"}],{duration:320,easing:"cubic-bezier(.2,.8,.3,1)"});continue;}const dx=old.x-now.x,dy=old.y-now.y;if(Math.abs(dx)+Math.abs(dy)>1)node.animate([{transform:"translate("+dx+"px,"+dy+"px)"},{transform:"none"}],{duration:node.classList.contains("task-row")?400:320,easing:"cubic-bezier(.2,.8,.3,1)"});}}
function render(force=false){
 const rows=active(),t=rows.find(x=>x.id===state.focused),attention=rows.some(x=>!x.stale&&(x.hasPendingApprovals||x.hasPendingUserInput)),expanded=state.hover||state.force||(attention&&prefs.expandOnAttention)||!state.connected||state.settings||!!state.milestone;
 const attentionKey=rows.filter(x=>!x.stale&&(x.hasPendingApprovals||x.hasPendingUserInput)).map(x=>x.id+":"+(x.pendingRuntimeRequest?.id||x.latestTurn?.turnId||"")).join("|");if(attentionKey&&attentionKey!==state.lastAttention&&prefs.soundOnAttention)invoke("attention_sound").catch(()=>{});state.lastAttention=attentionKey;
 const wasExpanded=root.classList.contains("expanded");root.classList.toggle("attention",attention&&expanded);root.classList.toggle("expanded",expanded);root.style.opacity=state.connected&&!rows.length&&!expanded&&!state.hover?"0":"1";if(expanded){body.hidden=false;root.classList.remove("closing");}else if(wasExpanded&&!body.hidden)root.classList.add("closing");
 $("status").textContent=!state.connected?"Setup":t?.stale?"Stale":phase(t||{})||"Idle";
 const brand=provider(t);if($("logo").dataset.brand!==brand){$("logo").dataset.brand=brand;$("logo").replaceChildren(providerMark(t));} $("logo").classList.toggle("pulse",!t?.stale&&["Working","Starting"].includes(phase(t||{})));
 $("clock").textContent=elapsed(t);$("count").textContent=rows.length>1?rows.length:"";$("demo-chip").hidden=!state.demo;$("offline-icon").hidden=state.connected&&!t?.stale;
 const width=notchWidth(rows.length,expanded);
 const detailKey=state.detail?.activities?.map(x=>[x.id,x.kind,x.summary,x.payload])||[];
 const key=JSON.stringify([state.connected,expanded,state.settings,rows.map(x=>[x.id,x.machineId,x.stale,x.title,phase(x),x.branch,x.latestTurn?.turnId,x.modelSelection?.model,x.latestTurn?.completedAt]),t?.id,detailKey,state.error,state.promptBusy,state.milestone,prefs,state.profiles,state.machineErrors,state.update,state.demo?.step,state.demo?.switched]);
 if(force||key!==state.lastRender){const oldVisuals=captureVisualPositions();state.lastRender=key;
  if(state.settings){if(!content.querySelector("#settings-panel")||force){content.replaceChildren(settingsView());}}
  else if(!state.connected){if(!content.querySelector("#token")){content.replaceChildren();const token=el("input");token.id="token";token.type="password";token.placeholder="Bearer token (optional)";const copy=btn("Copy command",async()=>{try{await navigator.clipboard.writeText("t3 auth session issue --token-only");copy.textContent="Copied";}catch{state.error="Run t3 auth session issue --token-only in your terminal.";render(true);}});append(content,el("h2","Connect to T3 Code"),el("p","Start T3 Code on this machine, then connect. You can also paste a bearer token." ,"subtle"),token,append(el("div",undefined,"buttons"),btn("Connect",()=>connect(token.value),true),copy),append(el("div",undefined,"buttons"),btn("Quick start",openWalkthrough),btn("Settings",openSettings)));}}
  else if(expanded){content.replaceChildren();if(state.milestone){const m=state.milestone,banner=el("div",undefined,"milestone"+(m.merge?" merged":""));append(banner,glyph(m.merge?"merge":"done",15),append(el("div",undefined,"milestone-text"),el("strong",m.title),m.subtitle?el("p",m.subtitle):null));banner.dataset.key=String(m.until);if(lastCelebration===m.until)banner.classList.add("settled");else{lastCelebration=m.until;if(m.merge&&prefs.confetti)showConfetti();}content.append(banner);}if(rows.length>1){
   const groups=new Map();for(const r of rows){const machine=r.machineId||"local";if(!groups.has(machine))groups.set(machine,{label:r.machineLabel||"Local",projects:new Map()});const g=groups.get(machine);const project=r.projectId||"unknown";if(!g.projects.has(project))g.projects.set(project,{title:state.shell.projects?.find(p=>p.id===project)?.title||"Project",items:[]});g.projects.get(project).items.push(r);}
   for(const [machine,g] of groups){if(groups.size>1||machine!=="local")content.append(el("h3",g.label.toUpperCase(),"machine-heading"));for(const {title:name,items} of g.projects.values()){const deck=el("div",undefined,"deck");for(const r of items){const card=el("button",undefined,"card"+(r.id===state.focused?" active":"")+(!r.stale&&(r.hasPendingApprovals||r.hasPendingUserInput)?" needs":""));card.dataset.visualKey="card:"+r.id;card.dataset.phase=cardStatus(r).toLowerCase().replace(/\s+/g,"-");append(card,append(el("div",undefined,"row"),providerMark(r,11),el("small",modelName(r))),el("strong",r.title),el("span",phase(r)+(phase(r)==="Done"?" · Dismiss":""),"phase"));const footer=card.lastElementChild;footer.classList.add("card-status");footer.textContent=cardStatus(r)+(cardStatus(r)==="Done"?" \u00b7 Dismiss":"");footer.prepend(el("i",undefined,"phase-dot"));if(elapsed(r)){const clock=el("time",elapsed(r),"card-time");clock.dataset.thread=r.id;footer.append(clock);}card.onclick=()=>{if(phase(r)==="Done"){markReviewed(r);updateShell(state.shell);}else{state.focused=r.id;state.detail=null;if(state.demo?.step===3){state.demo.switched=true;state.demo.caption="That is the switch. The notch follows the selected agent.";state.detail={id:r.id,activities:[]};}}render(true);poll(true);};deck.append(card);}append(content,g.projects.size>1?el("h3",name.toUpperCase(),"project-heading"):null,deck);}}
  }
  if(rows.length>1)content.append(el("div",undefined,"deck-divider"));if(t){const header=el("div",undefined,"thread-header");if(t.stale)content.append(el("p","Connection interrupted. Showing last known state.","subtle"));const identity=append(el("div",undefined,"thread-identity"),el("h3",(state.shell.projects?.find(p=>p.id===t.projectId)?.title||"T3NOTCH").toUpperCase()),el("h2",t.title));const phaseName=cardStatus(t);const headerRow=append(el("div",undefined,"row header-row"),identity,el("span",phaseName,"phase-chip phase-"+phaseName.toLowerCase().replace(/\s+/g,"-")));header.append(headerRow);const machine=append(el("div",undefined,"machine-info"),append(el("div",undefined,"row machine-row"),providerMark(t,11),el("span",modelName(t),"model-name"),el("i",undefined,"tiny-divider"),glyph("machine",9),el("span",t.machineLabel||state.descriptor?.label||"Local","machine-label"),el("span",t.machinePlatform||"Windows","platform-label")),append(el("div",undefined,"row machine-row"),glyph("clock",9),el("span",timingLabel(t),"machine-label"),t.branch?el("i",undefined,"tiny-divider"):null,t.branch?glyph("branch",9):null,t.branch?el("span",t.branch,"workspace-label"):null));append(content,header,machine);
   const all=activities(state.detail),tools=recentActivity(state.detail,prefs.activityRows);
   if(tools.length){const feed=el("div",undefined,"activity-feed");const title=el("div",undefined,"row");append(title,el("h3","ACTIVITY"),tools.some(a=>!a.done)?el("span",undefined,"streaming-caret"):null);append(feed,title,...tools.map(activityRow));content.append(feed);}
   const ctx=all.filter(a=>a.kind==="context-window.updated").at(-1)?.payload;if(ctx&&Number.isFinite(ctx.usedTokens)){headerRow.insertBefore(contextGauge(ctx),headerRow.lastChild);const row=el("div",undefined,"row spread context-detail");row.append(el("span","Context","subtle"),el("span",Math.round(ctx.usedTokens/1000)+"k"+(ctx.maxTokens?" / "+Math.round(ctx.maxTokens/1000)+"k":"")+(ctx.toolUses!=null?" · "+ctx.toolUses+" tools":""),"subtle"));content.append(row);}
   const plan=all.filter(a=>a.kind==="turn.plan.updated"&&(!t.latestTurn?.turnId||a.turnId===t.latestTurn.turnId)).at(-1)?.payload?.plan||[];
   if(plan.length){const tasks=el("div",undefined,"task-list");append(tasks,el("h3","TASKS"),...plan.slice(0,prefs.taskRows).map(p=>taskRow(p,t)));content.append(tasks);}
   if(plan.length>prefs.taskRows)content.querySelector(".task-list")?.append(el("div","+"+(plan.length-prefs.taskRows)+" more","subtle"));
   const pending=prompts(state.detail);if(pending.length&&!t.stale)content.append(promptCarousel(pending));else lastPromptSlide="";
   const actions=el("div",undefined,"buttons");if(phase(t)==="Done")actions.append(btn("Dismiss",()=>{markReviewed(t);updateShell(state.shell);render(true);}));if(!state.demo)actions.append(btn("Open in T3 Code",async()=>{try{await invoke("open_thread",{machineId:t.machineId||"local",threadId:t.rawId||t.id,desktop:prefs.openInDesktopApp});if(phase(t)==="Done"){markReviewed(t);updateShell(state.shell);render(true);}}catch(e){state.error=String(e);render(true);}}));if(!t.stale&&phase(t)!=="Done"&&(!t.protocolV2||t.activeRunId))actions.append(btn("Interrupt",()=>{if(confirm("Interrupt this turn?"))perform("interrupt",{turnId:t.protocolV2?t.activeRunId:t.latestTurn?.turnId},t.id);}));if(phase(t)==="Done"){actions.classList.add("review-bar");actions.prepend(append(el("span",undefined,"review-label"),glyph("done",10),el("span","Finished \u2014 not reviewed yet")));}content.append(actions);
  }else content.append(el("p","No agents running yet.","subtle"));
   if(state.demo){const controls=el("div",undefined,"buttons");if(state.demo.step===2)controls.append(btn("Try multiple agents",()=>{state.demo.step=3;demoFrame();},true));if(state.demo.step===3&&state.demo.switched)controls.append(btn("Test local connection",testDemoConnection,true));controls.append(btn("End walkthrough",endDemo));content.append(el("p","Quick start: "+state.demo.caption,"subtle"),controls);}else content.append(btn("Settings",openSettings));
  }
  $("error").textContent=state.error;if(expanded)animateVisualPositions(oldVisuals);
 }
 layout(width,expanded);sendWalkthroughState();
}
let lastSize="",layoutTarget=null,layoutApplied=null,layoutRunning=false;
function springProgress(t){const x=Math.min(1,Math.max(0,t));if(x===0||x===1)return x;const damping=.78,omega=2*Math.PI/.34,seconds=x*.52,wd=omega*Math.sqrt(1-damping*damping);return 1-Math.exp(-damping*omega*seconds)*(Math.cos(wd*seconds)+damping*omega/wd*Math.sin(wd*seconds));}
function paintGeometry(w,h){
 root.style.width=w+"px";root.style.height=h+"px";
 const top=14,b=Math.min(14+12*Math.min(1,Math.max(0,(h-32)/40)),h-top);
 $("shape").setAttribute("viewBox","0 0 "+w+" "+h);
 $("silhouette").setAttribute("d",`M0 0 Q${top} 0 ${top} ${top} V${h-b} Q${top} ${h} ${top+b} ${h} H${w-top-b} Q${w-top} ${h} ${w-top} ${h-b} V${top} Q${w-top} 0 ${w} 0 Z`);
}
async function animateLayout(){
 if(layoutRunning)return;layoutRunning=true;
 try{
  while(layoutTarget){
   const target=layoutTarget,start=layoutApplied||{w:436,h:32,display:target.display};
   const reduced=window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches;
   const duration=reduced||start.display!==target.display||!layoutApplied?0:520,started=performance.now();
   do{
    const fraction=duration?Math.min(1,(performance.now()-started)/duration):1,p=springProgress(fraction);
    const w=Math.max(200,Math.min(540,Math.round(start.w+(target.w-start.w)*p))),h=Math.max(32,Math.min(860,Math.round(start.h+(target.h-start.h)*p)));
    if(!layoutApplied||w!==layoutApplied.w||h!==layoutApplied.h||target.display!==layoutApplied.display){
     await invoke("fit",{width:w,height:h,display:target.display||null});layoutApplied={w,h,display:target.display};paintGeometry(w,h);
    }
    if(layoutTarget!==target||fraction===1)break;
    await new Promise(resolve=>setTimeout(resolve,24));
   }while(true);
   if(layoutTarget===target){layoutTarget=null;if(target.h===32&&!root.classList.contains("expanded")){body.hidden=true;root.classList.remove("closing");content.replaceChildren();lastPromptSlide="";}break;}
  }
 }catch(e){layoutTarget=null;lastSize="";console.error(e);}
 finally{layoutRunning=false;}
}
function layout(w,expanded){
 // Keep the content at its final width while the native clip animates around it.
 if(expanded)body.style.width=(w-28)+"px";
 const h=expanded?Math.min(860,32+body.scrollHeight):32;
 if(!layoutApplied)root.style.width=w+"px";
 const key=w+":"+h+":"+prefs.displayName;if(key===lastSize)return;
 lastSize=key;layoutTarget={w,h,display:prefs.displayName||""};animateLayout();
}
function savePref(key,value){prefs[key]=value;if(key==="watchMerges"||key==="askForgeForMerges")invoke("reset_merge_watch").catch(()=>{});try{localStorage.setItem("settings",JSON.stringify(prefs));}catch{};lastSize="";render(true);}
function toggle(label,key){const row=el("label",undefined,"setting");const input=el("input");input.type="checkbox";input.checked=!!prefs[key];input.onchange=()=>savePref(key,input.checked);return append(row,el("span",label),input);}
function rowsControl(label,key){const row=el("label",undefined,"setting");const input=el("select");for(let n=3;n<=8;n++){const o=el("option",n);o.value=n;input.append(o);}input.value=prefs[key];input.onchange=()=>savePref(key,Number(input.value));return append(row,el("span",label),input);}
async function showSettings(){state.settings=true;state.force=true;try{const [profiles,displays,startup]=await Promise.all([invoke("machines"),invoke("displays"),invoke("autostart",{enabled:null})]);Object.assign(state,{profiles,displays,startup});}catch(e){state.error=String(e);}await refreshRelay();render(true);}
function updateMessage(){const u=state.update;return ({unchecked:"Not checked yet",checking:"Checking for updates...",downloading:"Downloading signed update...",available:"Version "+u.version+" is available",ready:"Version "+u.version+" is ready to install","up-to-date":"You are up to date",error:u.error})[u.status]||u.status;}
function updateButtons(){const u=state.update;const b=[btn("Check now",()=>checkUpdates(false))];if(u.status==="available")b.push(btn("Download",downloadUpdate,true));if(u.status==="ready")b.push(btn("Install and relaunch",async()=>{if(!confirm("Install the signed update and relaunch T3Notch?"))return;try{await invoke("install_update");}catch(e){state.update={status:"error",error:String(e)};render(true);}},true));if(u.notes)b.push(btn("What's new",()=>{const p=el("p",u.notes,"subtle");content.append(p);lastSize="";render();}));return b;}
async function checkUpdates(auto){if(state.updateBusy)return;state.updateBusy=true;state.update={status:"checking"};render(true);try{state.update=await invoke("check_updates",{prerelease:prefs.includePrereleases});}catch(e){state.update={status:"error",error:String(e)};}finally{state.updateBusy=false;render(true);}window.__TAURI__.event.emitTo("settings","update-state",state.update).catch(()=>{});if(state.update.status==="available"&&auto&&prefs.automaticDownload)await downloadUpdate();}
async function downloadUpdate(){if(state.updateBusy)return;state.updateBusy=true;state.update={...state.update,status:"downloading"};render(true);try{state.update={...state.update,...await invoke("download_update")};}catch(e){state.update={status:"error",error:String(e)};}finally{state.updateBusy=false;render(true);window.__TAURI__.event.emitTo("settings","update-state",state.update).catch(()=>{});}}
let relayState={configured:false,active:false,environments:[]};
let relayBusy=false;
let relayMessage="";
async function refreshRelay(){try{relayState=await invoke("relay_status");}catch(e){relayMessage=String(e);}}
function relayPanel(){
 const panel=el("div");
 if(!relayState.configured){panel.append(el("p","T3 Connect public configuration is unavailable in this build. Direct machine pairing is still available.","subtle"));return panel;}
 panel.append(el("p","Development integration. Use only a short-lived template token issued by an authorized T3 Connect sign-in provider. Never use a password or a saved application credential.","subtle"));
 if(!relayState.active){
  const token=el("input");token.type="password";token.autocomplete="off";token.placeholder="Authorized template token";
  const begin=btn("Discover machines",async()=>{if(relayBusy)return;relayBusy=true;begin.disabled=true;const value=token.value;token.value="";try{relayState=await invoke("relay_begin",{token:value});relayMessage="";}catch(e){relayMessage=String(e);}finally{relayBusy=false;render(true);}},true);
  begin.disabled=relayBusy;append(panel,token,begin);
 }else{
  panel.append(el("p","Authorized temporary session","subtle"));
  if(!relayState.environments.length)panel.append(el("p","No linked environments.","subtle"));
  for(const env of relayState.environments){
   const pair=btn("Pair",async()=>{if(relayBusy)return;relayBusy=true;pair.disabled=true;try{await invoke("relay_pair",{id:env.environmentId});state.profiles=await invoke("machines");relayMessage="Machine paired.";}catch(e){relayMessage=String(e);}finally{relayBusy=false;render(true);poll(true);}});
   pair.disabled=relayBusy;panel.append(append(el("div",undefined,"row spread"),el("span",env.label||env.environmentId),pair));
  }
  const end=btn("End temporary session",async()=>{if(relayBusy)return;relayBusy=true;try{relayState=await invoke("relay_end");relayMessage="";}catch(e){relayMessage=String(e);}finally{relayBusy=false;render(true);}});
  end.disabled=relayBusy;panel.append(end);
 }
 if(relayMessage)panel.append(el("p",relayMessage,"subtle"));
 return panel;
}
function settingsView(){
 const view=el("div");view.id="settings-panel";
 append(view,append(el("div",undefined,"row spread"),el("h2","Settings"),btn("Done",()=>{state.settings=false;state.force=false;render(true);})));
 const section=(title,...items)=>append(view,append(el("div",undefined,"box settings-section"),el("h3",title),...items));
 section("ATTENTION",toggle("Open on questions","expandOnAttention"),toggle("Play a sound","soundOnAttention"),toggle("Keep finished agents pinned","keepFinishedUntilReviewed"));
 section("MILESTONES",toggle("Celebrate tasks and merges","celebrateMilestones"),toggle("Confetti on merges","confetti"),toggle("Watch branches for merges","watchMerges"),toggle("Ask GitHub about pull requests","askForgeForMerges"),btn("Preview task completion",()=>{celebrate("Plan complete","Preview");state.settings=false;render(true);}),btn("Preview merge",()=>{celebrate("Branch merged","Preview");state.settings=false;render(true);}));
 const display=el("select");for(const n of ["",...state.displays]){const o=el("option",n||"Default");o.value=n;display.append(o);}display.value=prefs.displayName;display.onchange=()=>savePref("displayName",display.value);
 const startup=el("input");startup.type="checkbox";startup.checked=state.startup;startup.onchange=async()=>{try{state.startup=await invoke("autostart",{enabled:startup.checked});}catch(e){state.error=String(e);}render(true);};
 section("DISPLAY",rowsControl("Activity rows","activityRows"),rowsControl("Task rows","taskRows"),append(el("label",undefined,"setting"),el("span","Display"),display),append(el("label",undefined,"setting"),el("span","Launch at login"),startup),toggle("Open in the T3 Code app","openInDesktopApp"));
 const machineRows=[];for(const m of state.profiles){const r=el("div",undefined,"box");const enabled=el("input");enabled.type="checkbox";enabled.checked=m.enabled;enabled.onchange=async()=>{try{await invoke("machine_change",{id:m.id,enabled:enabled.checked,remove:false});state.profiles=await invoke("machines");}catch(e){state.error=String(e);}render(true);poll(true);};append(r,append(el("label",undefined,"setting"),el("span",m.label),enabled),el("span",m.endpoint,"subtle"),btn("Remove",async()=>{if(!confirm("Remove this machine?"))return;try{await invoke("machine_change",{id:m.id,enabled:null,remove:true});state.profiles=await invoke("machines");}catch(e){state.error=String(e);}render(true);poll(true);}));machineRows.push(r);}
 const link=el("input");link.type="password";link.placeholder="Pairing link or backend URL";const code=el("input");code.type="password";code.placeholder="Pairing code (advanced)";const insecure=el("input");insecure.type="checkbox";const pair=btn("Add machine",async()=>{pair.disabled=true;try{await invoke("pair_machine",{link:link.value,code:code.value||null,insecure:insecure.checked});link.value="";code.value="";state.profiles=await invoke("machines");state.error="";}catch(e){state.error=String(e);}finally{pair.disabled=false;render(true);poll(true);}},true);
 section("MACHINES",el("p",state.localConnected?"Local · Connected":"Local · Not connected","subtle"),...machineRows,link,code,append(el("label"),insecure,el("span","Allow unencrypted HTTP for this machine")),pair,...state.machineErrors.map(e=>el("p",e,"subtle")));
 section("T3 CONNECT",relayPanel());
 section("UPDATES",toggle("Check automatically","automaticUpdates"),toggle("Download in the background","automaticDownload"),toggle("Include pre-releases","includePrereleases"),el("p",updateMessage(),"subtle"),...updateButtons());
 section("PREFERENCES",btn("Quick start",openWalkthrough),btn("Reset to defaults",()=>{prefs={...defaults};localStorage.removeItem("settings");render(true);}),el("span","T3Notch for Windows · Development build","subtle"));
 return view;
}
function openWalkthrough(){invoke("open_control",{mode:"walkthrough"}).catch(()=>startDemo());}
function openSettings(){invoke("open_control",{mode:"settings"}).catch(()=>showSettings());}
function sendWalkthroughState(){if(state.demo)window.__TAURI__.event.emitTo("walkthrough","walkthrough-state",{step:state.demo.step,caption:state.demo.caption||"",switched:!!state.demo.switched}).catch(()=>{});}
let demoRetry=null;
function cancelDemoRetry(){if(demoRetry!==null){clearTimeout(demoRetry);demoRetry=null;}}
function startDemo(){if(state.demo)return;if(state.busy){if(demoRetry===null)demoRetry=setTimeout(()=>{demoRetry=null;startDemo();},150);return;}cancelDemoRetry();state.demo={step:0,old:{shell:state.shell,detail:state.detail,focused:state.focused,connected:state.connected,seenActive:state.seenActive,completed:state.completed,reviewed:state.reviewed},started:new Date().toISOString()};state.settings=false;state.connected=true;state.force=true;state.seenActive=new Set();state.completed=new Set();state.reviewed=new Set();demoFrame();}
function demoFrame(){const d=state.demo;if(!d)return;if(d.step===3){const make=(id,title,provider,model,projectId)=>({id,rawId:id,machineId:"demo",projectId,machineLabel:"Demo machine",machinePlatform:"Windows",title,modelSelection:{provider,model},latestTurn:{turnId:id+":run",state:"running",startedAt:d.started}});state.shell={projects:[{id:"demo:project",title:"Demo project"},{id:"demo:other",title:"Second project"}],threads:[make("demo:one","Build a feature","codex","Codex","demo:project"),make("demo:two","Review changes","claude","Claude","demo:project"),make("demo:three","Run checks","cursor","Cursor","demo:other")]};state.focused="demo:one";state.detail={id:state.focused,activities:[]};d.caption="Three pretend agents. Press a different card to switch.";render(true);return;}const id="demo:agent",turn="demo-turn",steps=[{step:"Inspect the project",status:"completed"},{step:"Build the change",status:d.step>1?"completed":"inProgress"},{step:"Verify the result",status:d.step>1?"completed":"pending"}];const t={id,rawId:"agent",machineId:"demo",projectId:"demo:project",machineLabel:"Demo machine",machinePlatform:"Windows",title:"Build a feature",modelSelection:{provider:"codex",model:"Codex"},latestTurn:{turnId:turn,state:d.step>1?"completed":"running",startedAt:d.started,completedAt:d.step>1?new Date().toISOString():null},branch:"feature/demo",hasPendingUserInput:d.step===1};state.shell={projects:[{id:"demo:project",title:"Demo project"}],threads:[t]};state.focused=id;if(d.step>1){state.completed.add(id);state.seenActive.delete(id);}state.detail={id,activities:[{id:"a",kind:"tool.started",summary:"Read project started",tone:"tool",sequence:1,payload:{itemType:"file_change",detail:"README.md"}},{id:"b",kind:"tool.completed",summary:"Read project completed",tone:"tool",sequence:2,payload:{itemType:"file_change",detail:"README.md"}},{id:"c",kind:"turn.plan.updated",turnId:turn,sequence:3,payload:{plan:steps}}]};if(d.step===1)state.detail.activities.push({id:"d",kind:"user-input.requested",sequence:4,payload:{requestId:"demo-question",questions:[{id:"choice",header:"Choose an approach",question:"How should the demo continue?",options:[{label:"Continue",description:"Complete the plan"},{label:"Review",description:"Review the result"}]}]}});d.caption=["Hover to see what the agent is doing.","Answer the question directly in the notch.","The completed plan stays available for review."][Math.min(d.step,2)];render(true);if(d.step===0)setTimeout(()=>{if(state.demo===d&&d.step===0)advanceDemo();},2500);}
function advanceDemo(){if(!state.demo||state.demo.step>=2)return;state.demo.step++;demoFrame();if(state.demo.step===2)celebrate("All 3 tasks complete","");render(true);}
async function testDemoConnection(){const d=state.demo;if(!d||d.testing)return;d.testing=true;d.caption="Testing the local T3 Code connection...";render(true);try{const result=await invoke("connect",{token:null});if(state.demo===d){d.caption="Connected to T3 Code. "+(result.shell?.threads?.length??0)+" thread(s) found.";d.old.connected=true;}}catch(e){if(state.demo===d)d.caption="Connection test failed: "+String(e);}finally{if(state.demo===d){d.testing=false;render(true);}}}
function endDemo(){cancelDemoRetry();const d=state.demo;if(!d)return;Object.assign(state,d.old);state.demo=null;state.force=false;state.milestone=null;state.error="";try{localStorage.setItem("quick-start-seen","1");}catch{}render(true);poll(true);}
const accessPaths=new Map();
function selectAccessPaths(machines,history,now=Date.now()){
 const groups=new Map(),chosen=[];
 const priority=m=>m.id==="local"?0:m.id.startsWith("relay:")?2:1;
 for(const m of machines){const env=m.descriptor?.environmentId||m.id;if(!groups.has(env))groups.set(env,[]);groups.get(env).push(m);}
 for(const [env,paths] of groups){
  const available=paths.filter(m=>m.shell).sort((a,b)=>priority(a)-priority(b));
  const local=available.find(m=>m.id==="local"),direct=paths.find(m=>priority(m)===1),relay=available.find(m=>priority(m)===2);
  let h=history.get(env)||{path:null,failures:0,probes:0,probeAt:0,last:null};
  if(local){h={path:local.id,failures:0,probes:0,probeAt:0,last:local};chosen.push(local);}
  else if(direct&&relay){
   if(h.path===relay.id){
    if(!direct.shell){h.probes=0;h.probeAt=0;}
    else if(!h.probeAt||now-h.probeAt>=60000){h.probes++;h.probeAt=now;}
    if(h.probes>=2){h={path:direct.id,failures:0,probes:0,probeAt:0,last:direct};chosen.push(direct);}
    else{h.last=relay;chosen.push(relay);}
   }else if(direct.shell){h={path:direct.id,failures:0,probes:0,probeAt:0,last:direct};chosen.push(direct);}
   else{
    if(!direct.retrying)h.failures++;
    const unauthorized=/HTTP (401|403)|expired|pair again|unauthorized/i.test(direct.error||"");
    if(h.failures>=2||unauthorized||!h.last?.shell){h={path:relay.id,failures:0,probes:0,probeAt:0,last:relay};chosen.push(relay);}
    else if(h.last){chosen.push({...h.last,stale:true});}
   }
  }else if(available.length){const m=available[0];h={path:m.id,failures:0,probes:0,probeAt:0,last:m};chosen.push(m);}
  else if(h.last?.shell&&paths.some(m=>m.id===h.path)){chosen.push({...h.last,stale:true});}
  history.set(env,h);
 }
 for(const env of history.keys())if(!groups.has(env))history.delete(env);
 return chosen;
}
function combine(machines,history=new Map(),now=Date.now()){
 const result={threads:[],projects:[]};const seen=new Set();
 for(const m of selectAccessPaths(machines,history,now)){
  const environment=m.descriptor?.environmentId||m.id;if(seen.has(environment))continue;seen.add(environment);
  const prefix=encodeURIComponent(environment)+":";
  const label=m.descriptor?.label||m.id;
  const platform=[m.descriptor?.platform?.os,m.descriptor?.platform?.arch].filter(Boolean).join(" · ");
  for(const p of m.shell.projects||[])result.projects.push({...p,id:prefix+p.id});
  for(const raw of m.shell.threads||[]){const t=normalizeThread(raw,m.shell.schemaVersion);result.threads.push({...t,id:prefix+t.id,rawId:t.id,projectId:prefix+t.projectId,environmentId:environment,machineId:m.id,machineLabel:label,machinePlatform:platform,stale:!!m.stale});}
 }
 return result;
}
let nextLocalAttempt=0,localFailures=0;
const detailCache=new Map();
function detailCacheKey(t,m){return JSON.stringify([t.id,t.machineId||"",t.latestTurn?.turnId||"",m?.shell?.snapshotSequence??null]);}
async function connect(token){
 if(state.demo||state.busy)return;state.busy=true;
 try{const data=await invoke("connect",{token:token||null});state.localConnected=true;state.connected=true;state.descriptor=data.descriptor;state.localError=data.credentialWarning||"";localFailures=0;}
 catch(e){state.localError=String(e);localFailures=Math.min(localFailures+1,5);if(!state.connected)state.error=state.localError;}
 finally{state.busy=false;nextLocalAttempt=Date.now()+Math.min(60000,10000*Math.pow(2,Math.max(0,localFailures-1)));render(true);}
 await poll(true);
}
async function poll(force=false){
 if(state.demo||state.busy)return;state.busy=true;
 try{
  const data=await invoke("world");const ms=data.machines||[];
  state.localConnected=ms.some(m=>m.id==="local"&&m.shell);
  state.connected=ms.some(m=>m.shell);
  state.machineErrors=ms.filter(m=>m.error).map(m=>(m.descriptor?.label||m.id)+": "+m.error);
  state.error=data.vaultError||(!state.connected?(state.machineErrors[0]||state.localError):"");
  const result=combine(ms,accessPaths);if(result.threads.some(t=>t.stale))state.connected=true;updateShell(result);
  const t=active().find(x=>x.id===state.focused);
  if(t&&!t.stale){const m=ms.find(x=>x.id===t.machineId),key=detailCacheKey(t,m),cached=detailCache.get(t.id);
   const canReuse=!force&&m?.shell?.snapshotSequence!=null&&cached?.key===key&&Date.now()-cached.at<5000;
   const normalized=canReuse?cached.detail:normalizeDetail(await invoke("detail",{threadId:t.rawId,machineId:t.machineId}),t);
   if(!canReuse){detailCache.set(t.id,{key,detail:normalized,at:Date.now()});if(detailCache.size>64)detailCache.delete(detailCache.keys().next().value);}
   if(state.focused===t.id){
   state.detail=normalized;
   const plan=activities(state.detail).filter(a=>a.kind==="turn.plan.updated").at(-1)?.payload?.plan||[];
   const k=t.id+":"+JSON.stringify(plan);
   if(prefs.celebrateMilestones&&plan.length&&plan.every(p=>p.status==="completed")&&state.lastPlan&&state.lastPlan.id===t.id&&!state.lastPlan.done&&state.lastPlan.key!==k)celebrate(plan.length===1?"Task complete":"All "+plan.length+" tasks complete","");
   state.lastPlan={id:t.id,key:k,done:plan.length>0&&plan.every(p=>p.status==="completed")};
  }}
 }catch(e){state.error=String(e);}finally{state.busy=false;render(force);}
}
root.addEventListener("mouseenter",()=>{state.hover=true;render();});root.addEventListener("mouseleave",()=>{state.hover=false;render();});
let cursorBusy=false;setInterval(async()=>{if(cursorBusy)return;cursorBusy=true;try{const hover=await invoke("cursor_near",{expanded:!body.hidden});if(hover!==state.hover){state.hover=hover;render();}}catch{}finally{cursorBusy=false;}},100);$("strip").addEventListener("click",()=>{state.force=!state.force;render();});
let mergeBusy=false;setInterval(async()=>{if(state.demo||mergeBusy||!prefs.watchMerges||!prefs.celebrateMilestones)return;mergeBusy=true;try{const targets=active().filter(t=>t.machineId==="local"&&t.branch&&t.worktreePath).map(t=>({id:t.id,branch:t.branch,root:t.worktreePath}));const events=await invoke("watch_merges",{targets,forge:prefs.askForgeForMerges});if(events.length){celebrate("Branch merged",events[0].branch+" \u2192 "+events[0].base);render(true);}}catch{}finally{mergeBusy=false;}},15000);
setTimeout(()=>{if(prefs.automaticUpdates)checkUpdates(true);},15000);setInterval(()=>{if(prefs.automaticUpdates)checkUpdates(true);},21600000);
async function loop(){if(!state.demo&&!state.settings&&!state.localConnected&&Date.now()>nextLocalAttempt){await connect();}else await poll();setTimeout(loop,active().length?800:3000);}window.__TAURI__.event.listen("open-settings",openSettings).catch(()=>{});window.__TAURI__.event.listen("walkthrough-closed",()=>{endDemo();}).catch(()=>{});window.__TAURI__.event.listen("control-action",e=>{const {action,value}=e.payload||{};switch(action){case "preferences":{const old=prefs;prefs={...defaults};for(const k of Object.keys(defaults)){if(typeof value?.[k]===typeof defaults[k])prefs[k]=value[k];}for(const k of ["activityRows","taskRows"])prefs[k]=Math.min(8,Math.max(3,Math.round(prefs[k])));try{localStorage.setItem("settings",JSON.stringify(prefs));}catch{}if(old.watchMerges!==prefs.watchMerges||old.askForgeForMerges!==prefs.askForgeForMerges)invoke("reset_merge_watch").catch(()=>{});lastSize="";render(true);break;}case "preview":if(prefs.celebrateMilestones){celebrate(value==="merge"?"Branch merged":"All 4 tasks complete",value==="merge"?"t3code/preview \u2192 main":"");render(true);}break;case "refresh":poll(true);break;case "demo-start":if(!state.demo)startDemo();else sendWalkthroughState();break;case "demo-crowd":if(state.demo&&state.demo.step>=2){state.demo.step=3;demoFrame();}break;case "demo-tested":if(state.demo&&value===true)state.demo.old.connected=true;break;case "demo-end":endDemo();break;case "update-state":window.__TAURI__.event.emitTo("settings","update-state",state.update).catch(()=>{});break;}}).catch(()=>{});window.__TAURI__.event.listen("show-notch",()=>{state.force=true;render(true);}).catch(()=>{});render(true);loop();setInterval(()=>{const rows=active(),byId=new Map(rows.map(t=>[t.id,t]));const clock=$("clock"),label=elapsed(byId.get(state.focused));if(clock.textContent!==label)clock.textContent=label;for(const node of content.querySelectorAll(".card-time")){const value=elapsed(byId.get(node.dataset.thread));if(node.textContent!==value)node.textContent=value;}},1000);
