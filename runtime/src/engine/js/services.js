// Error numbers and preparation tickets are shared with webpromise.h.
function failure(code,what="operation") {
    const name=["","QuotaExceededError","NotFoundError","InvalidStateError","NotAllowedError",
        "AbortError","EncodingError","BusyError"][code]||"OperationError";
    return Object.assign(Error(what+" failed ("+name+")"),{code,name});
}
function prepare(code,...args){
    return temporary(()=>ticket(Number(words(device.prepare,code,args)),"prepare "+code));
}
function retained(data,fn){
    if(data instanceof WebBuffer)return temporary(()=>fn(bufferId(data)));
    return temporary(()=>{
        const b=raw(data),id=op(1,0,copy(b),b.length);
        if(!id)throw failure(1,"buffer");
        try{return fn(id);}finally{op(3,id);}
    });
}
// A passive wait never keeps shutdown alive. Cancel only the waiter,
// never already submitted storage, audio or GPU work.
const passive=new Set();
function until(poll,signal,endOnClose=false){
    return new Promise((resolve,reject)=>{
        function finish(f,v){
            passive.delete(check);
            signal?.removeEventListener("abort",cancel);
            f(v);
        }
        function cancel(){finish(reject,failure(5,"wait"));}
        function check(){
            if(closing||retired)return endOnClose?finish(resolve,null):cancel();
            try {const answer=poll();if(answer!==undefined)finish(resolve,answer);}
            catch(e){finish(reject,e);}
        }
        if(signal?.aborted)return cancel();
        if(closing||retired)return endOnClose?finish(resolve,null):cancel();
        signal?.addEventListener("abort",cancel);
        passive.add(check);
    });
}
pumps.push(()=>{for(const check of [...passive])check();});
class AbortController {
    constructor(){this.signal=Object.assign(new EventTarget(),{aborted:false});}
    abort(reason=failure(5)){
        if(this.signal.aborted)return;
        this.signal.aborted=true;this.signal.reason=reason;
        this.signal.dispatchEvent(new Event("abort"));
    }
}
zeus.nextAnimationFrame=({signal}={})=>new Promise((resolve,reject)=>{
    if(closing||retired||signal?.aborted)throw failure(5,"frame");
    const id=requestAnimationFrame(ms=>{clean();resolve(ms);});
    function clean(){signal?.removeEventListener("abort",cancel);windowEvents.removeEventListener("pagehide",cancel);}
    function cancel(){raf.delete(id);clean();reject(failure(5,"frame"));}
    signal?.addEventListener("abort",cancel);
    windowEvents.addEventListener("pagehide",cancel);
});
zeus.fetchByteLength=path=>job(11,local(path));
navigator.storage={estimate:async()=>({usage:await job(25),quota:64*1024*1024})};
zeus.saves.estimate=navigator.storage.estimate;
class Blob {
    #data;
    constructor(parts=[],options={}){
        const chunks=parts.map(b=>typeof b==="string"?utf8.encode(b):b instanceof Blob?b.#data:raw(b));
        this.size=chunks.reduce((sum,b)=>sum+b.length,0);
        this.type=options.type??"";
        this.#data=new Uint8Array(this.size);
        let pos=0;for(const b of chunks){this.#data.set(b,pos);pos+=b.length;}
    }
    async arrayBuffer(){return this.#data.slice().buffer;}
    async bytes(){return this.#data.slice();}
    async text(){return decoder.decode(this.#data);}
    slice(start,end,type){return new Blob([this.#data.subarray(start,end)],{type});}
}
async function queryLocalFonts(){
    const data=await job(13);
    const field=(offset,n=64)=>decoder.decode(data.subarray(offset,offset+n)).split("\0")[0];
    return Array.from({length:data.length/224},(_,i)=>{
        const p=i*224;
        return {postscriptName:field(p),fullName:field(p+64),family:field(p+128),style:field(p+192,32),
            blob:async()=>new Blob([await job(14,"",null,0,0,i)],{type:"font/ttf"})};
    });
}
navigator.keyboard={async getLayoutMap(){
    const map=new Map();
    for(let start=0;start<keyCodes.length;start+=32){
        await Promise.all(keyCodes.slice(start,start+32).map(async(code,i)=>{
            const value=decoder.decode(await job(15,"",null,0,0,start+i));
            if(value)map.set(code,value);
        }));
    }
    return map;
}};
const formats=["deflate","deflate-raw","gzip","zstd"];
function compressionFormat(format){
    const id=formats.indexOf(format);
    if(id<0)throw TypeError("Unknown compression format");
    return id;
}
zeus.compress=async(format,data)=>job(36,"",data,0,compressionFormat(format));
zeus.decompress=async(format,data)=>job(37,"",data,0,compressionFormat(format));
class CompressionStream {
    #id;
    constructor(format,decode=false){
        this.#id=op(decode?31:30,compressionFormat(format));
        if(!this.#id)throw failure(1,"compression stream");
        const endpoint=methods=>{
            let locked=false;
            return {get locked(){return locked;}, lock(){
                if(locked)throw TypeError("Stream locked");
                locked=true;
                let released=false;
                const stream={releaseLock(){if(!released){released=true;locked=false;}}};
                for(const [k,fn] of Object.entries(methods))stream[k]=(...args)=>{
                    if(released)throw TypeError("Lock released");
                    return fn(...args);
                };
                return stream;
            }};
        };
        const writer=endpoint({write:data=>this.write(data),close:()=>this.close(),abort:()=>this.cancel()});
        const reader=endpoint({read:async()=>{
            const data=await this.read();
            if(data.length)return {done:false,value:data};
            await this.cancel();return {done:true,value:undefined};
        },cancel:()=>this.cancel()});
        this.writable={get locked(){return writer.locked;},getWriter:writer.lock};
        this.readable={get locked(){return reader.locked;},getReader:reader.lock,cancel:()=>this.cancel()};
    }
    write(data){return job(32,"",data,0,this.#id);}
    close(){return job(33,"",null,0,this.#id);}
    read(room=65536){return this.#id?job(34,"",null,room,this.#id):Promise.resolve(new Uint8Array());}
    async cancel(){const id=this.#id;this.#id=0;if(id)await job(35,"",null,0,id);}
}
class DecompressionStream extends CompressionStream {constructor(format){super(format,true);}}
const sensors=[new Set(),new Set()];
class Sensor extends EventTarget {
    constructor(kind){super();this.kind=kind;this.activated=false;this.x=this.y=this.z=this.timestamp=null;}
    start(){
        const set=sensors[this.kind];
        if(!set.size)web.sensor(this.kind,1);
        set.add(this);
    }
    stop(){
        const set=sensors[this.kind];
        if(set.delete(this)&&!set.size)web.sensor(this.kind,0);
        this.activated=false;this.x=this.y=this.z=this.timestamp=null;
    }
    get hasReading(){return this.timestamp!==null;}
    read(){
        if(!sensors[this.kind].has(this))return null;
        return temporary(()=>{const p=alloc(32);return web.sensor_read(this.kind,p)?reading(p):null;});
    }
}
function reading(p){
    return {x:view.getFloat64(p,true),y:view.getFloat64(p+8,true),
        z:view.getFloat64(p+16,true),timestamp:view.getFloat64(p+24,true)};
}
function deliverSensor(e){
    const type=e.type.slice(6);
    for(const sensor of [...(sensors[e.sensorType]||[])]){
        if(type==="activate")sensor.activated=true;
        if(type==="reading")Object.assign(sensor,e.reading);
        if(type==="error")sensor.stop();
        sensor.dispatchEvent(new Event(type,{error:e.error}));
    }
}
class Accelerometer extends Sensor {constructor(){super(0);}}
class Gyroscope extends Sensor {constructor(){super(1);}}
Object.assign(globalThis,{CompressionStream,DecompressionStream,Blob,queryLocalFonts,Accelerometer,Gyroscope,AbortController});

// Keep the native reference private. A buffer is owned by one rank, and
// every operation submitted to the host takes its own snapshot or reference.
const adopt=Symbol(),handles=new WeakMap(),buffers=new FinalizationRegistry(id=>op(3,id));
function bufferId(data){
    const id=handles.get(data);
    if(!id)throw failure(3,"released buffer");
    return id;
}
class WebBuffer {
    constructor(data,id){
        if(data!==adopt)id=temporary(()=>{const b=raw(data);return op(1,0,copy(b),b.byteLength);});
        if(!id)throw failure(1,"buffer");
        handles.set(this,id);buffers.register(this,id,this);
    }
    get byteLength(){return op(4,bufferId(this));}
    retain(){return new WebBuffer(adopt,op(2,bufferId(this)));}
    release(){
        const id=handles.get(this);
        if(id){handles.delete(this);buffers.unregister(this);op(3,id);}
    }
    read(offset=0,count=this.byteLength-offset){
        if(!Number.isSafeInteger(offset)||!Number.isSafeInteger(count)||offset<0||count<0)throw RangeError("Invalid range");
        const key=bufferId(this),data=new Uint8Array(Math.max(0,Math.min(count,this.byteLength-offset)));
        for(let i=0;i<data.length;i+=1048576)temporary(()=>{
            const n=Math.min(1048576,data.length-i),p=alloc(n);
            if(op(5,key,p,n,offset+i)!==n)throw failure(3,"buffer read");
            data.set(bytes.subarray(p,p+n),i);
        });
        return data;
    }
}
class WebBufferBuilder {
    #chunks=[];
    append(data){this.#chunks.push(raw(data).slice());return this;}
    finish(){
        const data=new Uint8Array(this.#chunks.reduce((n,c)=>n+c.length,0));
        let at=0;
        for(const c of this.#chunks){data.set(c,at);at+=c.length;}
        const result=new WebBuffer(data);
        this.discard();return result;
    }
    discard(){this.#chunks.length=0;}
}
zeus.Buffer=WebBuffer;
zeus.BufferBuilder=WebBufferBuilder;
zeus.fetchBuffer=path=>job(10,local(path),null,0,0,0,true);
let starting=0,startupCalled=false;
zeus.startup=fn=>{
    if(startupCalled||isWorker||isDSP)throw failure(3,"startup");
    starting=1;startupCalled=true;
    return Promise.resolve().then(fn).then(v=>{starting=0;return v;},e=>{starting=-1;throw e;});
};
