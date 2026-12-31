// The AV1 decoder and frame pool stay on Zeus's media workers. Only the
// owning rank consumes decoder events or dispatches JS callbacks.
const codecs=(op,...args)=>temporary(()=>words(device.codecs,op,args));
function status(code){if(code<0n)throw Object.assign(Error("Video codec error "+(-code)),{code:Number(-code)});return Number(code);}
function configure(op,id,c){
    const cs=c.colorSpace??{};
    const color=(cs.primaries??0)|((cs.transfer??0)<<8)|(((cs.matrix??-1)+1)<<16)|
        ((cs.fullRange==null?0:cs.fullRange?2:1)<<24);
    return temporary(()=>codecs(op,id,...string(c.codec),c.codedWidth,c.codedHeight,c.rotation,
        +!!c.flip|(+!!c.optimizeForLatency<<1)|((c.maxDecodeThreads??0)<<2),color));
}
class EncodedVideoChunk {
    constructor({type,timestamp,duration,data}){
        if(!["key","delta"].includes(type))throw TypeError("Unknown chunk type");
        Object.assign(this,{type,timestamp,duration,data:raw(data).slice(),byteLength:data.byteLength});
    }
    copyTo(destination){raw(destination).set(this.data);}
}
class VideoFrame {
    constructor(id){
        if(!id)throw Error("No frame");
        this.id=id;
        temporary(()=>{
            const p=alloc(64);
            status(codecs(10,id,p));
            this.timestamp=Number(view.getBigInt64(p,true));
            const duration=Number(view.getBigInt64(p+8,true));
            this.duration=duration<0?null:duration;
            this.codedWidth=u32(p+16);this.codedHeight=u32(p+20);
            this.displayWidth=u32(p+24);this.displayHeight=u32(p+28);
            this.format=[null,"I400","I420","I422","I444"][u32(p+32)];
            this.rotation=u32(p+36);this.flip=!!u32(p+40);
            this.colorSpace={primaries:u32(p+44),transfer:u32(p+48),matrix:u32(p+52),fullRange:!!u32(p+56)};
            this.chromaSamplePosition=u32(p+60);
        });
    }
    clone(){return new VideoFrame(status(codecs(11,this.id)));}
    close(){if(this.id){codecs(12,this.id);this.id=0;}}
    copyToTexture(queue,destination){
        return this.upload(4,queue,destination);
    }
    copyPlaneToTexture(plane,queue,destination){
        if(!Number.isInteger(plane)||plane<0||plane>=this.layout().layout.length)throw RangeError("Invalid plane");
        return this.upload(1+plane,queue,destination);
    }
    async upload(format,queue,destination){
        await temporary(()=>ticket(status(codecs(14,this.id,format,queue.id,packed("TexelCopyTextureInfo",destination))),"frame upload"));
    }
    layout({format=this.format}={}){
        if(!this.id)throw failure(3,"closed frame");
        if(format!=="RGBA"&&format!==this.format)throw TypeError("Expected RGBA or native frame format");
        const w=this.codedWidth,h=this.codedHeight;
        const layout=[{stride:format==="RGBA"?4*w:w,offset:0}];
        let size=layout[0].stride*h;
        if(!["I400","RGBA"].includes(format)){
            const stride=format==="I444"?w:Math.ceil(w/2),n=stride*(format==="I420"?Math.ceil(h/2):h);
            layout.push({stride,offset:size},{stride,offset:size+n});size+=2*n;
        }
        return {layout,size,format};
    }
    allocationSize(options){return this.layout(options).size;}
    async copyTo(destination,options){
        const {layout,size,format}=this.layout(options);
        if(destination.byteLength<size)throw RangeError("Short destination");
        raw(destination).set(await ticket(status(codecs(13,this.id,format==="RGBA"?4:0)),"frame"));
        return layout;
    }
}
const decoders=new Set();
class VideoDecoder extends EventTarget {
    constructor({output,error,queued=false}){
        super();
        if(!queued&&(typeof output!=="function"||typeof error!=="function"))throw TypeError("Missing decoder callbacks");
        this.id=status(codecs(0));this.output=output;this.error=error;this.flushes=[];
        if(!this.id)throw Error("Decoder quota exceeded");
        if(queued)this.frames=[];
        this.generation=0;this.input=0;this.eof=false;
        decoders.add(this);
    }
    static createQueued(){return new VideoDecoder({queued:true});}
    static probe(data){
        return temporary(()=>{
            const p=alloc(24);
            status(codecs(15,copy(data),data.byteLength,p));
            const profile=u32(p+8),level=u32(p+12),tier=u32(p+16);
            const codec="av01."+profile+"."+String(level).padStart(2,"0")+(tier?"H":"M")+".08";
            return {codedWidth:u32(p),codedHeight:u32(p+4),profile,level,tier,monochrome:!!u32(p+20),codec};
        });
    }
    nextFrame(){
        if(!this.frames||!this.id)throw failure(3,"frame");
        if(this.frames.length)return this.frames.shift();
        if(this.fault&&!this.reported){this.reported=true;throw this.fault;}
        return null;
    }
    nextFrameAsync(options){return this.wait(true,options);}
    decodeReady(options){return this.wait(false,options);}
    async wait(frame,{signal}={}){
        if((frame&&!this.frames)||(!this.fault&&this.state!=="configured"))throw failure(3,"decoder");
        const generation=this.generation;
        return until(()=>{
            if(this.generation!==generation)throw failure(5,"decoder");
            if(frame&&this.frames.length)return this.frames.shift();
            if(this.fault)throw this.fault;
            if(frame?this.eof:this.decodeQueueSize<8)return null;
        },signal);
    }
    static async isConfigSupported(config){return {supported:configure(1,0,config)===1n,config};}
    configure(config){status(configure(2,this.id,config));this.eof=false;}
    get state(){return this.id?["unconfigured","configured","closed"][status(codecs(3,this.id))]:"closed";}
    get decodeQueueSize(){return this.id?status(codecs(4,this.id)):0;}
    decode(chunk){
        temporary(()=>status(codecs(5,this.id,+(chunk.type==="key"),chunk.timestamp,
            chunk.duration??-1,copy(chunk.data),chunk.byteLength)));
        this.input++;this.eof=false;
    }
    flush(){
        return new Promise((resolve,reject)=>{
            if(this.flushes.length>=16)throw failure(1,"flush");
            status(codecs(6,this.id));this.flushes.push({resolve,reject,input:this.input});
        });
    }
    reset(){status(codecs(7,this.id));this.abort();}
    close(){if(this.id){status(codecs(8,this.id));this.id=0;decoders.delete(this);this.abort();}}
    abort(){
        this.generation++;this.eof=false;
        for(const frame of this.frames?.splice(0)??[])frame.close();
        for(const job of this.flushes.splice(0))job.reject(failure(5,"decoder"));
    }
    pump(){
        for(let i=0;i<16&&this.id&&this.frames?.length!==256;i++){
            const event=codecs(9,this.id);
            if(event<=0n)break;
            const value=Number(event&0xffffffffn);
            switch(Number(event>>32n)){
                case 1:{
                    const frame=new VideoFrame(value);
                    if(this.frames)this.frames.push(frame);else this.output(frame);
                    break;
                }
                case 2:{
                    const job=this.flushes.shift();
                    if(job){this.eof=job.input===this.input;job.resolve();}
                    break;
                }
                case 3:this.dispatchEvent(new Event("dequeue"));break;
                case 4:{
                    const error=Object.assign(Error("Decode failed "+value),{code:value});
                    if(!this.frames){this.close();this.error(error);return;}
                    this.fault=error;decoders.delete(this);
                    for(const job of this.flushes.splice(0))job.reject(error);
                    return;
                }
            }
        }
    }
}
if(!isWorker&&!isDSP){
    Object.assign(globalThis,{VideoDecoder,VideoFrame,EncodedVideoChunk});
    pumps.push(()=>{for(const decoder of decoders)decoder.pump();});
}
