(function(imports,policy,bridge,role,abi){
"use strict";
const {zeus:native,web,env:{memory}}=imports, device=imports["web.v2"];
const turbo=role==="turbo", isWorker=role==="worker", isDSP=role==="dsp";
native.debug_write=web.log;
native.wgpu_call=device.wgpu;
let bytes = new Uint8Array(memory.buffer), view = new DataView(memory.buffer);
const u32 = p => view.getUint32(p, true);
const i16 = p => view.getInt16(p, true);
const put = (p, n) => view.setUint32(p, Number(n), true);
const u64 = p => view.getBigUint64(p, true);
const put64 = (p, n) => view.setBigUint64(p, BigInt(n), true);
const raw = x => ArrayBuffer.isView(x) ? new Uint8Array(x.buffer, x.byteOffset, x.byteLength) : new Uint8Array(x);
let next = 256;
// The first 16 MiB is always available to short-lived calls. Large
// transfers must skip any outstanding Turbo send and receive regions.
const reservations = new Map();
function growTo(end) {
    if (end <= bytes.length) return;
    const pages = Math.ceil((end-bytes.length)/65536);
    if (end > 0xffffffff || !policy(0,pages)) throw new RangeError("Cartridge memory exhausted");
    try { memory.grow(pages); } catch(e) { policy(1,pages); throw e; }
    bytes = new Uint8Array(memory.buffer);
    view = new DataView(memory.buffer);
}
function freeAddress(start,n) {
    for(const r of [...reservations.values()].sort((a,b)=>a.address-b.address)){
        if(start+n<=r.address) break;
        start=Math.max(start,Math.ceil((r.address+r.length)/8)*8);
    }
    return start;
}
function temporary(f) {
    const mark = next;
    try { return f(); } finally { next = mark; }
}
function alloc(n) {
    if (!Number.isSafeInteger(n) || n < 0 || n > 0xffffffff)
        throw new RangeError("Invalid device transfer size");
    const p = next+n <= (16<<20) ? next : freeAddress(next,n);
    const end = p + Math.ceil(n / 8) * 8;
    growTo(end);
    next = end;
    bytes.fill(0, p, next);
    return p;
}
function copy(data) {
    const b = raw(data), p = alloc(b.byteLength);
    bytes.set(b, p);
    return p;
}
function words(fn, id, args) {
    const p = alloc(args.length * 8);
    args.forEach((arg,i) => put64(p + i*8, arg ?? 0));
    return fn(id, p, args.length);
}
class TextEncoder {
    get encoding() { return "utf-8"; }
    encode(text = "") {
        const s = unescape(encodeURIComponent(String(text).toWellFormed()));
        const result = new Uint8Array(s.length);
        for (let i=0;i<s.length;i++) result[i] = s.charCodeAt(i);
        return result;
    }
    encodeInto(text, dest) {
        let read=0, written=0;
        for (const ch of String(text)) {
            const u=this.encode(ch);
            if (written+u.length>dest.length) break;
            dest.set(u,written); written+=u.length; read+=ch.length;
        }
        return {read,written};
    }
}
class TextDecoder {
    constructor(label="utf-8", options={}) {
        if (!/^utf-?8$/i.test(label)) throw new RangeError("Only UTF-8 is supported");
        this.fatal=!!options.fatal; this.ignoreBOM=!!options.ignoreBOM;
    }
    decode(data = new Uint8Array()) {
        const u = raw(data);
        let s = "";
        for (let i=0;i<u.length;i+=8192) s+=String.fromCharCode(...u.subarray(i,i+8192));
        try { s=decodeURIComponent(escape(s)); }
        catch(e) { if(this.fatal) throw e; s=s.replace(/[\x80-\xff]/g,"\ufffd"); }
        return this.ignoreBOM ? s : s.replace(/^\uFEFF/,"");
    }
}
const utf8 = new TextEncoder(), decoder = new TextDecoder();
function string(s) {
    const b = utf8.encode(String(s)), p = alloc(b.length + 1);
    bytes.set(b,p);
    return [p,b.length];
}
const text = (p,len) => decoder.decode(bytes.subarray(p,p+len));
function log(...args) {
    temporary(()=>native.debug_write(...string(args.map(x => x?.stack || String(x)).join(" "))));
}
const console = {log, debug:log, info:log, warn:log, error:log, trace:log, groupCollapsed:log, groupEnd(){},
    assert(test,...args){ if(!test) log("Assertion failed",...args); }};
class Event {
    constructor(type,init={}) { this.type=type; Object.assign(this,init); }
    preventDefault() { this.defaultPrevented=true; }
    stopPropagation() { this.cancelBubble=true; }
}
class EventTarget {
    #listeners = new Map();
    addEventListener(name,f) {
        if(!this.#listeners.has(name)) this.#listeners.set(name,new Set());
        if(f) this.#listeners.get(name).add(f);
    }
    removeEventListener(name,f) { this.#listeners.get(name)?.delete(f); }
    dispatchEvent(event) { return this._dispatch(event,this); }
    _dispatch(event,target) {
        event.target=target;
        event.currentTarget=this===windowEvents?globalThis:this;
        for(const f of this.#listeners.get(event.type)||[]) f.call(this,event);
        this["on"+event.type]?.(event);
        return !event.defaultPrevented;
    }
}
const windowEvents = new EventTarget();
let now=0, serial=0;
const raf=new Map(), timers=new Map(), pumps=[];
const performance={now:web.now,timeOrigin:0};
function requestAnimationFrame(fn) { raf.set(++serial,fn); return serial; }
function timer(repeat,fn,delay=0,...args) {
    const ms=Math.max(0,Number(delay)||0);
    timers.set(++serial,{fn,args,at:performance.now()+ms,repeat,ms});
    return serial;
}
let retired=false, closing=false;
const pending=new Map();
const op=(code,key=0,p=0,n=0,offset=0,arg=0)=>Number(device.operation(code,key,p,n,BigInt(offset),BigInt(arg)));
function unpack(key) {
    try {
        const n=op(4,key), data=new Uint8Array(n);
        for(let at=0;at<n;at+=1<<20)temporary(()=>{
            const size=Math.min(n-at,1<<20), p=alloc(size);
            if(op(5,key,p,size,at)!==size)throw Error("short buffer");
            data.set(bytes.subarray(p,p+size),at);
        });
        return data;
    }finally{op(3,key);}
}
function job(code,path="",data=null,offset=0,arg=0,handle=0,immutable=false){
    return new Promise((resolve,reject)=>temporary(()=>{
        const [p,n]=string(path);
        const source=data instanceof WebBuffer;
        const b=source||data==null?null:typeof data==="string"?utf8.encode(data):raw(data);
        const k=source?bufferId(data):b?op(1,0,copy(b),b.length):0;
        if(b&&!k)throw Error("buffer quota exceeded");
        const id=op(code,k||handle,p,n,offset,arg);
        if(k&&!source)op(3,k);
        ticket(id,path,immutable).then(resolve,reject);
    }));
}
function ticket(id,path,immutable=false){
    return new Promise((resolve,reject)=>{
        if(!id||id>0xffffffff)throw failure(Math.floor(Number(id)/4294967296)||1,path);
        pending.set(Number(id),{resolve,reject,path,immutable});
    });
}
pumps.push(()=>{
    for(const [id,{resolve,reject,path,immutable}] of pending)temporary(()=>{
        const p=alloc(24), state=op(0,id,p);
        if(state===1)return;
        pending.delete(id);
        const error=Number(u64(p));
        if(state!==2||error)reject(failure(error||5,path));
        else {
            const value=Number(u64(p+8));
            resolve(!u64(p+16)?value:immutable?new WebBuffer(adopt,value):unpack(value));
        }
    });
});
function local(url){
    const name=String(url).replace(/^cart:\/\/\//,"").replace(/^\.\//,"");
    if(/[:\\%#]|(^|\/)\.{1,2}(\/|$)|^\//.test(name))throw TypeError("expected a cartridge path");
    return name;
}
class URL {
    constructor(path,base="cart:///"){
        const at=String(base);
        if(!at.startsWith("cart:///"))throw TypeError("offline");
        this.href="cart:///"+local(String(path).startsWith("cart:///")?path:at.slice(8,at.lastIndexOf("/")+1)+String(path).replace(/^\.\//,""));
    }
    toString(){return this.href;}
}
class Response {
    constructor(data,status=200){this.status=status;this.ok=status===200;this.data=data;}
    async arrayBuffer(){return this.data.slice().buffer;}
    async text(){return decoder.decode(this.data);}
    async json(){return JSON.parse(await this.text());}
}
const sources=new WeakMap();
async function fetch(url){
    const path=local(url);
    try{
        const res=new Response(await job(10,path));sources.set(res,path);return res;
    }catch(e){if(e.code===2)return new Response(new Uint8Array(),404);throw e;}
}
const WA=WebAssembly;
const instantiate=WA.instantiate.bind(WA);
const loadHelper=path=>bridge("wasm",local(path));
WA.compileStreaming=async response=>{
    const path=sources.get(await response);
    if(!path)throw new WA.CompileError("expected a declared cartridge helper");
    return loadHelper(path);
};
WA.instantiateStreaming=async(response,imports={})=>{
    const module=await WA.compileStreaming(response);
    return {module,instance:await instantiate(module,imports)};
};
const zeus={
    movieTracks:path=>job(44,local(path)),
    gpuMemory:()=>temporary(()=>{
        const p=alloc(40);
        if(!native.gpu_memory(p))throw new Error("GPU memory unavailable");
        return {budget:u64(p),used:u64(p+8),available:u64(p+16),device:u64(p+24),shared:!!bytes[p+32]};
    }),
    setScaling:mode=>!!native.scaling(mode),
    attract:()=>!!native.attract(),loading:v=>native.loading(Math.round(v*1000)),
    exit:()=>{retired=true;},wasm:async(path,imports={})=>instantiate(loadHelper(path),imports),
    saves:{read:path=>job(20,path),write:async(path,data)=>{await job(21,path,data);},
        remove:async(path,options={})=>{await job(22,path,null,0,+(options===true||!!options.recursive));},mkdir:path=>job(23,path),list:path=>job(24,path)},
    fetchRange:(path,offset,count)=>job(12,local(path),null,offset,count),
};
function getGamepads(){
    return temporary(()=>{
        const p=alloc(4*384);
        web.gamepads(p,4*384);
        return padsAt(p);
    });
}
function padsAt(p){
        return Array.from({length:4},(_,i)=>{
            const b=p+i*384;
            return !bytes[b+68]?null:{id:text(b,64).split("\0")[0],index:i,connected:true,
                mapping:bytes[b+69]?"standard":"",timestamp:view.getFloat64(b+72,true),
                vibrationActuator:{
                    playEffect:async(type,o={})=>{
                        const triggers=type==="trigger-rumble";
                        if(!triggers && type!=="dual-rumble")throw failure(3,"rumble");
                        return ticket(device.effect(i,Math.min(0xffffffff,Math.max(0,o.duration||0)),
                            triggers?0:o.strongMagnitude??0,triggers?0:o.weakMagnitude??0,
                            triggers?o.leftTrigger??0:0,triggers?o.rightTrigger??0:0),"effect");
                    },
                    reset:()=>ticket(temporary(()=>words(device.prepare,20,[i])),"reset")
                },
                axes:Array.from({length:4},(_,j)=>view.getFloat64(b+80+j*8,true)),
                buttons:Array.from({length:17},(_,j)=>{const a=b+112+j*16;
                    return {pressed:!!bytes[a],touched:!!bytes[a+1],value:view.getFloat64(a+8,true)};})};
        });
}
const navigator={getGamepads,language:temporary(()=>{const p=alloc(64);return text(p,Math.min(64,web.language(p,64)));})};
Object.assign(globalThis,{Zeus:zeus,navigator,window:globalThis,self:globalThis,Event,EventTarget,URL,
    console,TextEncoder,TextDecoder,performance,fetch,Response,requestAnimationFrame,cancelAnimationFrame:id=>raf.delete(id),
    addEventListener:windowEvents.addEventListener.bind(windowEvents),removeEventListener:windowEvents.removeEventListener.bind(windowEvents),
    close:zeus.exit,setTimeout:timer.bind(null,false),setInterval:timer.bind(null,true),
    clearTimeout:id=>timers.delete(id),clearInterval:id=>timers.delete(id)});
const ports=new Set();
class MessagePort extends EventTarget{
    constructor(id){super();this.id=id;ports.add(this);}
    postMessage(data,transfer=[]){bridge("post",this.id,{data},transfer.transfer??transfer);}
    terminate(){if(ports.delete(this))bridge("stop",this.id);}
}
if(!isWorker&&!isDSP&&!turbo)globalThis.Worker=class Worker extends MessagePort{
    constructor(path,options={}){super(bridge("spawn",local(path),0));this.name=options.name||"";}
};
const parent=isWorker||isDSP?new MessagePort(0):null;
if(isWorker)globalThis.postMessage=parent.postMessage.bind(parent);
pumps.push(()=>{
    for (const port of ports) {
        for(let i=0;i<256&&ports.has(port);i++){
            const msg=bridge("poll",port.id);
            if(!msg)break;
            const event=new Event("message",msg);
            if(port===parent&&isWorker){windowEvents.dispatchEvent(event);globalThis.onmessage?.(event);}
            else port.dispatchEvent(event);
        }
        if(!ports.has(port)||port===parent)continue;
        const message=bridge("error",port.id);
        if(message){
            const err=new Event("error",{message});
            port.dispatchEvent(err);
            port.terminate();
            if(!err.defaultPrevented)throw Error(message);
        }
    }
});
