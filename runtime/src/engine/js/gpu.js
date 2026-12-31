// Convert WebGPU dictionaries into Zeus's checked wasm32 WebGPU ABI.
const key=s=>String(s).toLowerCase().replace(/[-_]/g,"");
const nativeGPU = Object.fromEntries(abi.calls.map((s,i)=>[s.slice(4),i]));
const gpu=(op,...args)=>temporary(()=>{
    const id=typeof op==="number"?op:nativeGPU[op];
    if(id===undefined)throw new TypeError("Unknown GPU operation "+op);
    const value=words(native.wgpu_call,id,args.map(x=>x instanceof GPUObject?x.id:x));
    // Futures encode the owner in the high byte and need all 64 bits.
    return [0x1002,0x1003,0x1008,0x1009].includes(id)?value:Number(value);
});
const bits=new DataView(new ArrayBuffer(8));
function f32(x){bits.setFloat32(0,x,true);return bits.getUint32(0,true);}
function f64(x){bits.setFloat64(0,x,true);return bits.getBigUint64(0,true);}
function enumValue(type,value) {
    const t=abi.enums[type], v=t[key(value)];
    if(v===undefined) throw new TypeError("Invalid "+type+" value "+value);
    return v;
}
function extent(x) {
    return Array.isArray(x)||ArrayBuffer.isView(x)?{width:x[0],height:x[1]??1,depthOrArrayLayers:x[2]??1}:x;
}
function packed(type,x,at) {
    type=key(type);
    const [size,fields]=abi.structs[type];
    const p=at??alloc(size);
    if(x==null) x={};
    if(type==="extent3d") x=extent(x);
    if(type==="origin3d"&&Array.isArray(x))x={x:x[0],y:x[1],z:x[2]};
    if(type==="color"&&(Array.isArray(x)||ArrayBuffer.isView(x)))x={r:x[0],g:x[1],b:x[2],a:x[3]};
    if(type==="texelcopybufferinfo")x={buffer:x.buffer,layout:x};
    if(type==="bindgroupentry"){
        const resource=x.resource;
        x=resource instanceof GPUObject?{...x,[resource.kind==="Sampler"?"sampler":"textureView"]:resource}:{...x,...resource};
    }
    if(type==="shadermoduledescriptor"){
        if(!(x.code instanceof ArrayBuffer || ArrayBuffer.isView(x.code)) || x.code.byteLength%4)
            throw new TypeError("expected declared SPIR-V 1.6 bytes");
        const src=alloc(16);
        put(src+4,1);put(src+8,x.code.byteLength/4);put(src+12,copy(x.code));
        put(p,src);
    }
    if(type==="surfacedescriptor") {
        const chain=alloc(8);
        put(chain+4,0x5a450001);put(p,chain);
    }
    for(const [name,offset,t,pointer,def] of fields) {
        const pos=p+offset;
        if(name==="nextInChain"||name==="chain"||name.endsWith("Count")&&fields.some(([n,o,ty])=>o===offset+4&&ty.startsWith("array<")))continue;
        let v=x[name];
        if(t.startsWith("array<")){
            if(!v) continue;
            if(name==="constants")v=Object.entries(v).map(([key,value])=>({key,value}));
            const inner=t.slice(6,-1);
            put(pos-4,v.length);
            if(!v.length)continue;
            const struct=inner.startsWith("struct.")?key(inner.slice(7)):null;
            const stride=struct?abi.structs[struct][0]:4;
            const start=alloc(stride*v.length);put(pos,start);
            for(let i=0;i<v.length;i++){
                const loc=start+i*stride,a=v[i];
                if(struct){if(a!=null)packed(struct,a,loc);}
                else put(loc,inner.startsWith("enum.")?enumValue(inner.slice(5),a):a.id);
            }
        } else if(t.startsWith("struct.")){
            if(v==null&&(pointer||def==="zero"))continue;
            if(pointer)put(pos,packed(t.slice(7),v));
            else packed(t.slice(7),v,pos);
        } else if(t.startsWith("object.")){
            if(v!=null&&v!=="auto")put(pos,v.id);
        } else if(t.includes("string")){
            if(v==null)put(pos+4,0xffffffff);
            else {const [s,n]=string(v);put(pos,s);put(pos+4,n);}
        } else if(t.startsWith("enum.")) {
            const e=t.slice(5);
            put(pos,v==null?(abi.enums[e][key(def??"undefined")]??0):enumValue(e,v));
        } else {
            if(v==null){
                if(def==null)continue;
                v=def;
                if(typeof v==="string"&&v.startsWith("constant."))v=v.includes("clear_value")?NaN:-1;
                if(v==="none")v=0;
                if(v==="all")v=15;
                if(v==="render_attachment")v=16;
            }
            if(t==="uint64"||t.startsWith("bitflag."))put64(pos,v);
            else if(t.startsWith("float64"))view.setFloat64(pos,v,true);
            else if(t.includes("float32"))view.setFloat32(pos,v,true);
            else if(t==="uint16")view.setUint16(pos,v,true);
            else put(pos,v);
        }
    }
    return p;
}

const gpuCleanup=new FinalizationRegistry(([type,id])=>gpu(type+"Release",id));
class GPUObject extends EventTarget {
    constructor(kind,id,descriptor={}){
        super();
        if(!id)throw new Error("WebGPU could not create "+kind+" "+(descriptor.label||""));
        this.kind=kind;this.id=id;this.label=descriptor.label||"";
        gpuCleanup.register(this,[kind,id],this);
    }
    release(){if(this.id){gpuCleanup.unregister(this);gpu(this.kind+"Release",this.id);this.id=0;}}
    op(name,...args){return gpu(this.kind+name,this,...args);}
    create(name,d={}){return temporary(()=>wrap(name,this.op("Create"+name,packed(name+"Descriptor",d)),d));}
    getBindGroupLayout(i){return wrap("BindGroupLayout",this.op("GetBindGroupLayout",i));}
    async getCompilationInfo(){return {messages:[]};}
    insertDebugMarker(label){temporary(()=>this.op("InsertDebugMarker",...string(label)));}
    pushDebugGroup(label){temporary(()=>this.op("PushDebugGroup",...string(label)));}
    popDebugGroup(){this.op("PopDebugGroup");}
    destroy(){if(this.id){this.op("Destroy");this.release();}}
}
function wrap(kind,id,d={}) {
    const Class=types[kind]||GPUObject;
    return new Class(kind,id,d);
}
const pendingGPU=new Map();
function future(id){
    if(!id)return Promise.reject(new Error("GPU request failed"));
    return new Promise((resolve,reject)=>pendingGPU.set(id,{resolve,reject}));
}
let gpuDevice;
const devicesById=new Map();
function gpuInfo(adapter){
    return temporary(()=>{
        const p=alloc(60);
        adapter.op("GetInfo",p);
        return {vendor:"",device:"",architecture:"",description:"",backendType:u32(p+36),
            adapterType:u32(p+40),vendorID:u32(p+44),deviceID:u32(p+48),
            subgroupMinSize:u32(p+52),subgroupMaxSize:u32(p+56)};
    });
}
function gpuEvents() {
    if(!gpuDevice)return;
    temporary(()=>{
        const p=alloc(512*32);
        const count=gpu(0x1005,p,32,0);
        for(let i=0;i<count;i++){
            const e=p+512*i,id=u64(e),status=u32(e+12),msg=text(e+32,Math.min(480,u32(e+28)));
            const target=devicesById.get(Number(u64(e+16)))?.deref()??gpuDevice;
            if(u32(e+8)===5){
                target._lost({reason:status===2?"destroyed":"unknown",message:msg});
                devicesById.delete(target.id);
                continue;
            }
            const wait=pendingGPU.get(id);
            if(wait){pendingGPU.delete(id);if(status===1)wait.resolve(Number(u64(e+16)));else wait.reject(new Error(msg||"GPU request failed"));}
            else if(msg){console.error(msg);target.dispatchEvent(new Event("uncapturederror",{error:new Error(msg)}));}
        }
    });
}
pumps.push(gpuEvents);
class GPUBuffer extends GPUObject {
    constructor(kind,id,d){
        super(kind,id,d);this.size=d.size;this.usage=d.usage;this.ranges=[];
        this.mapState=d.mappedAtCreation?"mapped":"unmapped";this.mode=2;this.offset=0;this.length=d.size;
    }
    async mapAsync(mode,offset=0,size=this.size-offset){
        if(this.mapState!=="unmapped")throw failure(3,"map");
        this.mapState="pending";this.mode=mode;this.offset=offset;this.length=size;
        try {await future(gpu(0x1002,this,mode,offset,size));this.mapState="mapped";}
        catch(e){this.mapState="unmapped";throw e;}
    }
    getMappedRange(offset=0,size=this.size-offset){
        if(this.mapState!=="mapped"||offset<this.offset||size<0||offset+size>this.offset+this.length)throw new RangeError("Unmapped GPU buffer range");
        if(this.ranges.some(r=>r.offset<offset+size&&offset<r.offset+r.range.byteLength))
            throw new RangeError("Mapped ranges overlap");
        const range=new ArrayBuffer(size);
        if(this.mode===1)temporary(()=>{const p=alloc(size);
            if(gpu(0x1006,this,offset,size,p)!==1)throw new Error("GPU buffer read failed");
            new Uint8Array(range).set(bytes.subarray(p,p+size));});
        this.ranges.push({range,offset});return range;
    }
    unmap(){
        for(const {range,offset} of this.ranges){
            if(this.mode===2)temporary(()=>{if(gpu(0x1007,this,offset,range.byteLength,copy(range))!==1)throw new Error("GPU buffer write failed");});
            range.transfer(0);
        }
        this.ranges=[];this.op("Unmap");this.mapState="unmapped";
    }
}
class GPUTexture extends GPUObject {
    constructor(kind,id,d){
        super(kind,id,d);
        Object.assign(this,{width:1,height:1,depthOrArrayLayers:1,mipLevelCount:1,sampleCount:1,dimension:"2d"},extent(d.size));
        for(const k of ["mipLevelCount","sampleCount","dimension","format","usage"]) if(d[k]!=null)this[k]=d[k];
    }
    get textureBindingViewDimension(){return this.dimension==="2d"&&this.depthOrArrayLayers>1?"2d-array":this.dimension;}
    createView(desc){return temporary(()=>wrap("TextureView",this.op("CreateView",desc?packed("TextureViewDescriptor",desc):0),desc));}
}
class GPUQueue extends GPUObject {
    submit(commands){temporary(()=>this.op("Submit",commands.length,copy(Uint32Array.from(commands,x=>x.id))));
        for(const cmd of commands)cmd.release();}
    writeBuffer(buffer,offset,data,start=0,size){
        const stride=data.BYTES_PER_ELEMENT||1;
        const b=raw(data).subarray(start*stride,size==null?undefined:(start+size)*stride);
        for(let i=0;i<b.length;i+=8388608)temporary(()=>{const block=b.subarray(i,i+8388608);this.op("WriteBuffer",buffer,offset+i,copy(block),block.length);});
    }
    writeTexture(dest,data,layout,size){temporary(()=>this.op("WriteTexture",packed("TexelCopyTextureInfo",dest),copy(data),data.byteLength,
        packed("TexelCopyBufferLayout",layout),packed("Extent3D",size)));}
    async writeBufferAsync(buffer,offset,data,start=0,size=data.byteLength-start){
        await retained(data,id=>prepare(1,this.id,buffer.id,offset,id,start,size));
    }
    async writeTextureAsync(dest,data,layout,size){
        await retained(data,id=>prepare(2,this.id,packed("TexelCopyTextureInfo",dest),
            packed("TexelCopyBufferLayout",layout),id,packed("Extent3D",size)));
    }
    copyExternalImageToTexture(from,to,size){
        if(from.source instanceof VideoFrame){
            return temporary(()=>ticket(status(codecs(14,from.source.id,4,this.id,
                packed("TexelCopyTextureInfo",to))),"frame upload"));
        }
        const source=from.source, w=source.width, h=source.height;
        const data=raw(source.data);
        let pixels=data;
        if(from.flipY){pixels=new Uint8Array(data.length);for(let y=0;y<h;y++)pixels.set(data.subarray(y*w*4,(y+1)*w*4),(h-1-y)*w*4);}
        const origin=from.origin||[0,0];
        this.writeTexture(to,pixels,{bytesPerRow:w*4,rowsPerImage:h,offset:4*((origin.x??origin[0]??0)+w*(origin.y??origin[1]??0))},size);
    }
    onSubmittedWorkDone(){return future(gpu(0x1003,this));}
}

class GPUCommandEncoder extends GPUObject {
    beginRenderPass(d){return temporary(()=>wrap("RenderPassEncoder",this.op("BeginRenderPass",packed("RenderPassDescriptor",d)),d));}
    beginComputePass(d={}){return temporary(()=>wrap("ComputePassEncoder",this.op("BeginComputePass",packed("ComputePassDescriptor",d)),d));}
    clearBuffer(b,offset=0,size=b.size-offset){this.op("ClearBuffer",b,offset,size);}
    copyBufferToBuffer(a,ao,b,bo,n){
        if(ao instanceof GPUBuffer){n=b??a.size;b=ao;ao=bo=0;}
        this.op("CopyBufferToBuffer",a,ao,b,bo,n);
    }
    copyBufferToTexture(a,b,n){temporary(()=>this.op("CopyBufferToTexture",packed("TexelCopyBufferInfo",a),packed("TexelCopyTextureInfo",b),packed("Extent3D",n)));}
    copyTextureToTexture(a,b,n){temporary(()=>this.op("CopyTextureToTexture",packed("TexelCopyTextureInfo",a),packed("TexelCopyTextureInfo",b),packed("Extent3D",n)));}
    copyTextureToBuffer(a,b,n){temporary(()=>this.op("CopyTextureToBuffer",packed("TexelCopyTextureInfo",a),packed("TexelCopyBufferInfo",b),packed("Extent3D",n)));}
    resolveQuerySet(...args){this.op("ResolveQuerySet",...args);}
    writeTimestamp(set,index){this.op("WriteTimestamp",set,index);}
    finish(d={}){
        const cmd=temporary(()=>wrap("CommandBuffer",this.op("Finish",packed("CommandBufferDescriptor",d)),d));
        this.release();return cmd;
    }
}
class GPUComputePassEncoder extends GPUObject {
    setImmediates(offset,data,start=0,size){
        const stride=data.BYTES_PER_ELEMENT??1;
        const b=raw(data).subarray(start*stride,size===undefined?undefined:(start+size)*stride);
        temporary(()=>this.op("SetImmediates",offset,copy(b),b.length));
    }
    setPipeline(v){this.op("SetPipeline",v);}
    setBindGroup(index,group,offsets=[],start=0,count=offsets.length-start){
        temporary(()=>this.op("SetBindGroup",index,group??0,count,count?copy(new Uint32Array(offsets.slice(start,start+count))):0));
    }
    dispatchWorkgroups(x,y=1,z=1){this.op("DispatchWorkgroups",x,y,z);}
    dispatchWorkgroupsIndirect(...args){this.op("DispatchWorkgroupsIndirect",...args);}
    end(){this.op("End");this.release();}
}
class GPURenderPassEncoder extends GPUComputePassEncoder {
    setVertexBuffer(i,b,offset=0,size=b?.size-offset){this.op("SetVertexBuffer",i,b??0,offset,b?size:0);}
    setIndexBuffer(b,format,offset=0,size=b.size-offset){this.op("SetIndexBuffer",b,enumValue("index_format",format),offset,size);}
    setViewport(...args){this.op("SetViewport",...args.map(f32));}
    setScissorRect(...args){this.op("SetScissorRect",...args);}
    setStencilReference(v){this.op("SetStencilReference",v);}
    setBlendConstant(v){temporary(()=>this.op("SetBlendConstant",packed("Color",v)));}
    draw(n,instances=1,start=0,first=0){this.op("Draw",n,instances,start,first);}
    drawIndexed(n,instances=1,start=0,base=0,first=0){this.op("DrawIndexed",n,instances,start,base,first);}
    drawIndexedIndirect(...args){this.op("DrawIndexedIndirect",...args);}
    drawIndirect(...args){this.op("DrawIndirect",...args);}
    beginOcclusionQuery(index){this.op("BeginOcclusionQuery",index);}
    endOcclusionQuery(){this.op("EndOcclusionQuery");}
    executeBundles(bundles){temporary(()=>this.op("ExecuteBundles",bundles.length,copy(Uint32Array.from(bundles,x=>x.id))));}
}
class GPURenderBundleEncoder extends GPURenderPassEncoder {
    finish(d={}){
        const bundle=temporary(()=>wrap("RenderBundle",this.op("Finish",packed("RenderBundleDescriptor",d)),d));
        this.release();return bundle;
    }
}
function limits(device){
    return temporary(()=>{
        const [size,fields]=abi.structs.limits,p=alloc(size),result={};
        device.op("GetLimits",p);
        for(const [name,offset,t] of fields) if(name!=="nextInChain")result[name]=t==="uint64"?Number(u64(p+offset)):u32(p+offset);
        return result;
    });
}
class GPUDevice extends GPUObject {
    constructor(...args){
        super(...args);
        this.features=new Set(["core-features-and-limits"]);
        this.limits=limits(this);this.queue=wrap("Queue",this.op("GetQueue"));
        this.lost=new Promise(resolve=>{this._lost=resolve;});
        devicesById.set(this.id,new WeakRef(this));
    }
    destroy(){super.destroy();this._lost({reason:"destroyed",message:"Device destroyed"});}
    createQuerySet(d){
        if(d.type==="timestamp"&&!this.features.has("timestamp-query"))
            throw new TypeError("Request timestamp-query when creating the device");
        return Object.assign(this.create("QuerySet",d),{count:d.count,type:d.type});
    }
    async createComputePipelineAsync(d){return wrap("ComputePipeline",await temporary(()=>future(gpu(0x1009,this,packed("ComputePipelineDescriptor",d)))),d);}
    async createRenderPipelineAsync(d){return wrap("RenderPipeline",await temporary(()=>future(gpu(0x1008,this,packed("RenderPipelineDescriptor",d)))),d);}
    pushErrorScope(type){this.op("PushErrorScope",enumValue("error_filter",type));}
    async popErrorScope(){return temporary(()=>{
        const p=alloc(512);gpu(0x1004,this,p);
        if(u32(p+12)!==1)throw new Error("No matching GPU error scope");
        return u32(p+28)?new Error(text(p+32,Math.min(u32(p+28),480))):null;
    });}
}
for(const kind of ["Buffer","Texture","Sampler","ShaderModule","BindGroup","BindGroupLayout","PipelineLayout",
    "CommandEncoder","RenderBundleEncoder"]){
    GPUDevice.prototype["create"+kind]=function(d={}){return this.create(kind,d);};
}
class GPUAdapter extends GPUObject {
    constructor(...args){
        super(...args);this.features=new Set(["core-features-and-limits"]);
        for(const name of ["timestamp-query","depth-clip-control","texture-compression-bc",
            "texture-compression-etc2","texture-compression-astc","shader-f16","indirect-first-instance",
            "rg11b10ufloat-renderable","clip-distances","dual-source-blending","subgroups"])
            if(this.op("HasFeature",enumValue("feature_name",name)))this.features.add(name);
        this.limits=limits(this);this.info=gpuInfo(this);
    }
    async requestDevice(options={}){
        for(const f of options.requiredFeatures??[])if(!this.features.has(f))throw new Error("Unsupported WebGPU feature "+f);
        for(const [k,v] of Object.entries(options.requiredLimits??{}))
            if(!(k in this.limits)||!Number.isSafeInteger(v)||v<0||(k.startsWith("min")?v<this.limits[k]:v>this.limits[k]))
                throw new Error("GPU limit exceeded "+k);
        gpuDevice=wrap("Device",temporary(()=>gpu(0x1001,this,packed("DeviceDescriptor",options))));
        gpuDevice.adapterInfo=this.info;
        for(const feature of options.requiredFeatures??[])gpuDevice.features.add(feature);
        return gpuDevice;
    }
}
const types={Buffer:GPUBuffer,Texture:GPUTexture,CommandEncoder:GPUCommandEncoder,Queue:GPUQueue,Device:GPUDevice,Adapter:GPUAdapter,
    RenderPassEncoder:GPURenderPassEncoder,ComputePassEncoder:GPUComputePassEncoder,RenderBundleEncoder:GPURenderBundleEncoder};
let instance=0;
navigator.gpu={
    getPreferredCanvasFormat(){return "rgba8unorm";},
    async requestAdapter(){
        instance ||= gpu("CreateInstance",0);
        if(!instance)return null;
        return wrap("Adapter",gpu(0x1000,instance,0));
    },
    wgslLanguageFeatures:new Set()
};
let resizeJobs=0;
class GPUCanvasContext {
    getCapabilities(){
        return {formats:["rgba8unorm","rgba8unorm-srgb"],usages:23,presentModes:["fifo"],alphaModes:["opaque"]};
    }
    constructor(canvas){this.canvas=canvas;}
    configure(desc){
        try {
            this.surface ||= temporary(()=>gpu("InstanceCreateSurface",instance,packed("SurfaceDescriptor",{})));
            this.config=desc;this.resize();
        }catch(e){this.config=null;throw e;}
    }
    resize(){
        const {width,height}=this.canvas;
        this.width=width;this.height=height;
        temporary(()=>gpu("SurfaceConfigure",this.surface,packed("SurfaceConfiguration",{
            usage:16,...this.config,width,height,alphaMode:"opaque",presentMode:"mailbox"})));
    }
    async configureAsync(desc){
        if(this.pending)throw failure(7,"resize");
        this.surface ||= temporary(()=>gpu("InstanceCreateSurface",instance,packed("SurfaceDescriptor",{})));
        const {width,height}=this.canvas;
        const config={...desc,viewFormats:[...(desc.viewFormats??[])]};
        const result=temporary(()=>words(device.prepare,3,[this.surface,packed("SurfaceConfiguration",{
            usage:16,...config,width,height,alphaMode:"opaque",presentMode:"mailbox"})]));
        if(!result||result>>32n)throw failure(Number(result>>32n)||1,"resize");
        this.pending=true;resizeJobs++;
        try{
            await until(()=>{
                if(this.current)return;
                const state=temporary(()=>words(device.prepare,4,[result]));
                if(!state)return;
                if(state>>32n)throw failure(Number(state>>32n),"resize");
                this.width=width;this.height=height;this.config=config;
                return true;
            });
        }finally{this.pending=false;resizeJobs--;}
    }
    getConfiguration(){return this.config;}
    unconfigure(){
        if(!this.config)return;
        this.current?.release();this.current=null;
        gpu("SurfaceUnconfigure",this.surface);this.config=null;
    }
    getCurrentTexture(){
        if(!this.config)throw new Error("Canvas context is not configured");
        if(this.current)return this.current;
        if(!this.pending&&(this.width!==this.canvas.width||this.height!==this.canvas.height))this.resize();
        return temporary(()=>{
            const p=alloc(12);
            gpu("SurfaceGetCurrentTexture",this.surface,p);
            const texture=u32(p+4);
            if(!texture)throw Error("Cannot acquire display texture, status "+u32(p+8));
            return this.current=wrap("Texture",texture,{...this.config,size:[this.width,this.height]});
        });
    }
}
class HTMLCanvasElement extends EventTarget {
    constructor(){
        super();this.style={};this.width=globalThis.innerWidth;this.height=globalThis.innerHeight;
        this.ownerDocument=globalThis.document;
    }
    dispatchEvent(event){
        super.dispatchEvent(event);
        if(event.bubbles&&!event.cancelBubble)document._dispatch(event,this);
        if(event.bubbles&&!event.cancelBubble)windowEvents._dispatch(event,this);
        return !event.defaultPrevented;
    }
    get clientWidth(){return this.width;}
    get clientHeight(){return this.height;}
    getContext(kind){return kind==="webgpu"?(this.context??=new GPUCanvasContext(this)):null;}
    getBoundingClientRect(){return {x:0,y:0,left:0,top:0,width:this.width,height:this.height,right:this.width,bottom:this.height};}
    setAttribute(name,v){this[name]=v;}
}
const innerWidth=web.inner(0),innerHeight=web.inner(1);
Object.assign(globalThis,{innerWidth,innerHeight,devicePixelRatio:1,HTMLCanvasElement,GPUCanvasContext,GPUBuffer,GPUTexture,
    GPUCommandEncoder,GPURenderBundleEncoder,GPURenderPassEncoder,GPUComputePassEncoder,GPUDevice,GPUQueue,GPUAdapter,
    GPUShaderStage:{VERTEX:1,FRAGMENT:2,COMPUTE:4},GPUMapMode:{READ:1,WRITE:2},GPUColorWrite:{RED:1,GREEN:2,BLUE:4,ALPHA:8,ALL:15},
    GPUTextureUsage:{COPY_SRC:1,COPY_DST:2,TEXTURE_BINDING:4,STORAGE_BINDING:8,RENDER_ATTACHMENT:16},
    GPUBufferUsage:{MAP_READ:1,MAP_WRITE:2,COPY_SRC:4,COPY_DST:8,INDEX:16,VERTEX:32,UNIFORM:64,STORAGE:128,INDIRECT:256,QUERY_RESOLVE:512}});
const canvas=zeus.canvas=new HTMLCanvasElement();
function element(name){if(name==="canvas")return canvas;throw new Error("Unsupported element "+name);}
globalThis.document=Object.assign(new EventTarget(),{createElement:element,createElementNS:(_,name)=>element(name),
    querySelector:s=>s==="canvas"?canvas:null,body:{contains:node=>node===canvas,appendChild(node){return node;}},defaultView:globalThis});
canvas.ownerDocument=document;
canvas.requestPointerLock=()=>ticket(device.pointer_lock(1),"pointer lock");
document.exitPointerLock=()=>{device.pointer_lock(0);};
Object.defineProperty(document,"hidden",{get:()=>!!web.hidden()});
Object.defineProperty(document,"visibilityState",{get:()=>document.hidden?"hidden":"visible"});
navigator.virtualKeyboard=Object.assign(new EventTarget(),{
    boundingRect:{x:0,y:0,width:0,height:0},show:()=>web.keyboard(1),hide:()=>web.keyboard(0)
});
function present(){
    const ctx=canvas.context;
    if(ctx?.current){gpu("SurfacePresent",ctx.surface);ctx.current.release();ctx.current=null;}
}

// The vector and sprite coprocessor consumes the same pointer-free batch as lib/vector.c.
zeus.vector={
    ADDITIVE:1,LOAD:2,RESET:4,ALIASED:8,RGB:0,GREEN:16,AMBER:32,WHITE:48,
    prepare(format="rgba8unorm"){return !!gpu(0x100f,enumValue("texture_format",format));},
    fromSVG(svg,old=0){
        return temporary(()=>{
            const error=alloc(256), scene=gpu(0x100a,old,...string(svg),error,256);
            if(!scene)throw Error(text(error,256).split("\0")[0]||"SVG refused");
            return scene;
        });
    },
    fromFile(data){return temporary(()=>gpu(0x100b,copy(data),data.byteLength));},
    findPart(scene,name){return temporary(()=>gpu(0x100c,scene,...string(name)));},
    release(scene){gpu(0x100d,scene);},
    begin(clear=0,style={}){
        const batch=[clear,style.flags??0,style.seed??0,...[style.width??1,style.intensity??1,
            style.persistence??0,style.bloom??0,style.jitter??0,style.falloff??0].map(f32),0];
        let last=-1;
        const path=[];
        function paint(width,color,evenOdd){
            batch.push(3,color,f32(width),+evenOdd,path.length);
            for(const word of path)batch.push(word);
            path.length=0;
        }
        return {
            get room(){return Math.max(0,262144-batch.length-path.length-(path.length?5:0));},
            part(scene,id,matrix,tint=0xffffffff){
                if(!id)throw RangeError("Invalid vector part");
                return this.transform(scene,matrix,tint,id);
            },
            polyline(points,width,color){
                this.moveTo(...points[0]);for(const point of points.slice(1))this.lineTo(...point);
                return this.stroke(width,color);
            },
            polygon(points,color){
                this.moveTo(...points[0]);for(const point of points.slice(1))this.lineTo(...point);
                return this.closePath().fill(color);
            },
            circle(x,y,r,width,color){
                const k=r*0.5522847498307936;
                this.moveTo(x+r,y).bezierCurveTo(x+r,y+k,x+k,y+r,x,y+r)
                    .bezierCurveTo(x-k,y+r,x-r,y+k,x-r,y).bezierCurveTo(x-r,y-k,x-k,y-r,x,y-r)
                    .bezierCurveTo(x+k,y-r,x+r,y-k,x+r,y).closePath();
                return width?this.stroke(width,color):this.fill(color);
            },
            bezier(x,y,a,b,c,d,u,v,width,color){return this.moveTo(x,y).bezierCurveTo(a,b,c,d,u,v).stroke(width,color);},
            line(x,y,u,v,width,color){
                batch.push(4,color,...[width,x,y,u,v].map(f32));return this;
            },
            draw(scene,x,y,angle=0,scale=1,tint=0xffffffff){
                const c=Math.cos(angle)*scale,s=Math.sin(angle)*scale;
                return this.transform(scene,[c,s,-s,c,x,y],tint);
            },
            transform(scene,matrix,tint=0xffffffff,part=0){
                if(matrix.length!==6)throw TypeError("Expected six transform values");
                if(part)batch.push(2,scene,part);else batch.push(1,scene);
                batch.push(...matrix.map(f32),tint);return this;
            },
            sprite(texture,{matrix,u=0,v=0,width=1,height=1,tint=0xffffffff,flags=0}){
                if(matrix.length!==6)throw TypeError("Expected six transform values");
                if(this.room<15)throw new RangeError("Sprite batch full");
                if(last<0||last+4+11*batch[last+3]!==batch.length||batch[last+1]!==texture.id||batch[last+2]!==flags){
                    last=batch.length;batch.push(5,texture.id,flags,0);
                }
                batch[last+3]++;
                for(const x of matrix)batch.push(f32(x));
                batch.push(f32(u),f32(v),f32(width),f32(height),tint);return this;
            },
            sprites(texture,items,flags=0){
                for(const item of items)this.sprite(texture,{flags,...item});
                return this;
            },
            moveTo(x,y){path.push(0,f32(x),f32(y));return this;},
            lineTo(x,y){path.push(1,f32(x),f32(y));return this;},
            quadraticCurveTo(x,y,u,v){path.push(2,...[x,y,u,v].map(f32));return this;},
            bezierCurveTo(a,b,c,d,x,y){path.push(3,...[a,b,c,d,x,y].map(f32));return this;},
            closePath(){path.push(4);return this;},
            stroke(width,color){paint(width,color,false);return this;},
            fill(color,evenOdd=false){paint(0,color,evenOdd);return this;},
            encode(encoder,target){
                if(path.length)throw Error("Unfinished vector path");
                if(batch.length>262144)throw new RangeError("Vector batch full");
                temporary(()=>{
                    if(!gpu(0x100e,encoder,target,copy(new Uint32Array(batch)),batch.length*4))
                        throw Error("Vector encode failed");
                });
            }
        };
    }
};
