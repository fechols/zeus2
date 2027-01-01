// Numeric calls are shared with sdk/lib/webaudio_calls.h.
const audioBits=(op,...args)=>temporary(()=>words(device.audio,op,args));
const audio=(...args)=>Number(audioBits(...args));
function audioFloat(...args){bits.setUint32(0,audio(...args),true);return bits.getFloat32(0,true);}
function audioTime(...args){bits.setBigUint64(0,audioBits(...args),true);return bits.getFloat64(0,true);}
class AudioParam {
    constructor(id){this.id=id;}
    get value(){return audioFloat(48,this.id);}
    set value(v){audio(49,this.id,f32(v));}
    get defaultValue(){return audioFloat(50,this.id);}
    get minValue(){return audioFloat(51,this.id);}
    get maxValue(){return audioFloat(52,this.id);}
    setValueAtTime(v,t){audio(55,this.id,f32(v),f64(t));return this;}
    linearRampToValueAtTime(v,t){audio(56,this.id,f32(v),f64(t));return this;}
    exponentialRampToValueAtTime(v,t){audio(57,this.id,f32(v),f64(t));return this;}
    setTargetAtTime(v,t,c){audio(58,this.id,f32(v),f64(t),f64(c));return this;}
    setValueCurveAtTime(values,t,duration){
        const a=Float32Array.from(values);
        temporary(()=>audio(59,this.id,copy(a),a.length,f64(t),f64(duration)));return this;
    }
    cancelAndHoldAtTime(t){audio(61,this.id,f64(t));return this;}
    cancelScheduledValues(t){audio(60,this.id,f64(t));return this;}
}
class AudioNode extends EventTarget {
    constructor(context,id){
        super();if(!id)throw Error("Audio node refused");
        this.context=context;this.id=id;trackAudio(this);
    }
    connect(dest,out=0,input=0){
        if(dest instanceof AudioParam)audio(33,this.id,dest.id,out);
        else{audio(32,this.id,dest.id,out,input);return dest;}
    }
    disconnect(dest,output,input){
        if(typeof dest==="number")audio(35,this.id,dest);
        else if(!dest)audio(34,this.id);
        else if(output===undefined)audio(36,this.id,dest.id);
        else if(input===undefined)audio(37,this.id,dest.id,output);
        else audio(38,this.id,dest.id,output,input);
    }
    get numberOfInputs(){return audio(39,this.id);}
    get numberOfOutputs(){return audio(40,this.id);}
    dispose(){releaseAudio(this);}
    release(){this.dispose();}
}
class StreamingAudioSource extends AudioNode {
    play(){if(!audio(600,this.id))throw Error("Invalid stream");}
    pause(){audio(601,this.id);}
    seek(seconds){if(!audio(602,this.id,f64(seconds)))throw RangeError("Invalid seek");}
    get position(){return audioTime(604,this.id);}
    get duration(){return audioTime(605,this.id);}
    get loop(){return !!this._loop;}
    set loop(v){this._loop=!!v;audio(603,this.id,+!!v);}
    get state(){return ["closed","paused","playing","ended","error"][audio(606,this.id)];}
    ended({signal}={}){return until(()=>{
        const state=this.state;
        if(state==="closed"||state==="error")throw Error("Stream "+state);
        if(state==="ended")return true;
    },signal);}
}
class GainNode extends AudioNode {
    constructor(ctx,options={}){
        super(ctx,audio(26,ctx.id));this.gain=new AudioParam(audio(76,this.id));
        this.gain.value=options.gain??1;
    }
}
class AudioScheduledSourceNode extends AudioNode {
    constructor(...args){
        super(...args);
        watchAudio(this,"ended");
    }
    ended({signal}={}){
        return until(()=>{
            const v=temporary(()=>words(device.prepare,15,[this.id]));
            if(v>>32n)throw failure(Number(v>>32n),"source ended");
            if(v)return true;
        },signal);
    }
    start(when=0){audio(62,this.id,f64(when));}
    stop(when=0){audio(63,this.id,f64(when));}
}
const waves=["sine","square","sawtooth","triangle","custom"];
class OscillatorNode extends AudioScheduledSourceNode {
    constructor(ctx,options={}){
        super(ctx,audio(28,ctx.id));
        this.frequency=new AudioParam(audio(77,this.id));
        this.detune=new AudioParam(audio(78,this.id));
        this.frequency.value=options.frequency??440;
        this.detune.value=options.detune??0;
        if(options.periodicWave)this.setPeriodicWave(options.periodicWave);else this.type=options.type??"sine";
    }
    setPeriodicWave(wave){audio(81,this.id,wave.id);}
    get type(){return waves[audio(79,this.id)];}
    set type(w){if(!waves.includes(w))throw TypeError("Unknown wave");audio(80,this.id,waves.indexOf(w));}
}
class AudioBuffer {
    constructor(id){
        if(!id)throw Error("Audio buffer refused");
        this.id=id;this.sampleRate=audioFloat(148,id);this.length=audio(149,id);
        this.duration=this.length/this.sampleRate;this.numberOfChannels=audio(151,id);
        this.channels=new Map();trackAudio(this);
    }
    getChannelData(i){
        if(!Number.isInteger(i)||i<0||i>=this.numberOfChannels)throw RangeError("Invalid channel");
        if(!this.channels.has(i)){
            const data=new Float32Array(this.length);
            for(let offset=0;offset<data.length;offset+=65536)temporary(()=>{
                const n=Math.min(65536,data.length-offset),p=alloc(4*n);
                audio(152,this.id,p,n,i,offset);
                data.set(new Float32Array(memory.buffer,p,n),offset);
            });
            this.channels.set(i,data);
        }
        return this.channels.get(i);
    }
    copyFromChannel(dst,ch,offset=0){dst.set(this.getChannelData(ch).subarray(offset,offset+dst.length));}
    copyToChannel(src,ch,offset=0){this.getChannelData(ch).set(src.subarray(0,this.length-offset),offset);}
    sync(){
        for(const [i,data] of this.channels)for(let offset=0;offset<data.length;offset+=65536)temporary(()=>{
            const part=data.subarray(offset,offset+65536);
            audio(153,this.id,copy(part),part.length,i,offset);
        });
    }
    release(){releaseAudio(this);}
}
class AudioBufferSourceNode extends AudioScheduledSourceNode {
    constructor(ctx,options={}){
        super(ctx,audio(19,ctx.id));this.buffer=options.buffer??null;
        this.playbackRate=new AudioParam(audio(65,this.id));
        this.detune=new AudioParam(audio(66,this.id));
        this.loop=options.loop??false;
        setup(this,options,["loopStart","loopEnd","playbackRate","detune"]);
    }
    set loop(v){audio(68,this.id,+!!v);}
    get loop(){return !!audio(67,this.id);}
    start(when=0,offset=0,duration){
        if(this.buffer){this.buffer.sync();audio(64,this.id,this.buffer.id);}
        if(duration===undefined)audio(73,this.id,f64(when),f64(offset));
        else audio(74,this.id,f64(when),f64(offset),f64(duration));
    }
}
const decodes=new Map();
pumps.push(()=>{
    for(const [id,{resolve,reject}] of decodes){
        const result=audio(155,id);
        if(result===1)continue;
        decodes.delete(id);
        if(result>3)resolve(new AudioBuffer(result));else reject(failure(result===2?6:result===3?1:5,"audio decode"));
    }
});
class AudioContext extends EventTarget {
    static async createAsync(){return new AudioContext(preparedContext,await prepare(10));}
    constructor(token,id){
        super();this.id=token===preparedContext?id:audio(5);
        if(!this.id)throw Error("Only one live AudioContext per cartridge");
        this.destination=new AudioNode(this,audio(10,this.id));
        this.sampleRate=audioFloat(12,this.id);
        this.audioWorklet=new AudioWorklet();
        this.listener={id:audio(11,this.id)};
        params(this.listener,139,"positionX positionY positionZ forwardX forwardY forwardZ upX upY upZ");
        watchAudio(this,"statechange");
        trackAudio(this);
    }
    get currentTime(){return audioTime(13,this.id);}
    get baseLatency(){return audioTime(9,this.id);}
    get state(){return ["suspended","running","closed"][audio(14,this.id)];}
    async close(){await job(40,"",null,0,0,this.id);}
    release(){releaseAudio(this);}
    async createBufferAsync(channels,frames,rate){return new AudioBuffer(await prepare(11,this.id,channels,frames,f32(rate)));}
    createPeriodicWave(real,imag,options){return new PeriodicWave(this,{real,imag,...options});}
    async createPeriodicWaveAsync(real,imag,options={}){
        const id=await waveArgs(this,{real,imag,...options},(...a)=>prepare(12,...a));
        return new PeriodicWave(this,{},preparedContext,id);
    }
    createDelay(maxDelayTime=1){return new DelayNode(this,{maxDelayTime});}
    createChannelMerger(numberOfInputs=6){return new ChannelMergerNode(this,{numberOfInputs});}
    createChannelSplitter(numberOfOutputs=6){return new ChannelSplitterNode(this,{numberOfOutputs});}
    createIIRFilter(feedforward,feedback){return new IIRFilterNode(this,{feedforward,feedback});}
    async suspend(){await job(41,"",null,0,0,this.id);}
    async resume(){await job(42,"",null,0,0,this.id);}
    createGain(){return new GainNode(this);}
    createOscillator(){return new OscillatorNode(this);}
    async openStream(path,{track=0}={}){
        if(!Number.isInteger(track)||track<0||track>=64)throw RangeError("Invalid track");
        return new StreamingAudioSource(this,await job(43,local(path),null,track,0,this.id));
    }
    createBufferSource(){return new AudioBufferSourceNode(this);}
    createBuffer(channels,frames,rate){return new AudioBuffer(audio(15,this.id,channels,frames,f32(rate)));}
    decodeAudioData(data){
        return new Promise((resolve,reject)=>temporary(()=>{
            const id=retained(data,handle=>audio(154,this.id,handle));
            if(!id)throw Error("Audio decode refused");
            decodes.set(id,{resolve,reject});
        }));
    }
}
const preparedContext=Symbol();
const audioCallbacks=new Map();
const audioCleanup=new FinalizationRegistry(id=>{audioCallbacks.delete(id);audio(4,id);});
function trackAudio(obj){audioCleanup.register(obj,obj.id,obj);}
function releaseAudio(obj){
    if(!obj.id)return;
    audioCleanup.unregister(obj);audioCallbacks.delete(obj.id);audio(4,obj.id);obj.id=0;
}
function watchAudio(obj,type){
    audioCallbacks.set(obj.id,{type,target:new WeakRef(obj)});
    if(type==="ended")audio(3,obj.id,1,obj.id);
    else temporary(()=>words(device.prepare,14,[obj.id,1,obj.id]));
}
pumps.push(()=>{
    if(!audioCallbacks.size)return;
    temporary(()=>{
        const p=alloc(16*32);
        const count=audio(1,p,32);
        for(let i=0;i<count;i++){
            const id=Number(u64(p+16*i+8)),item=audioCallbacks.get(id);
            if(item?.type==="ended")audioCallbacks.delete(id);
            item?.target.deref()?.dispatchEvent(new Event(item.type));
        }
    });
});
function params(node,first,names){
    names.split(" ").forEach((name,i)=>node[name]=new AudioParam(audio(first+i,node.id)));
}
function setup(node,opts,names){
    for(const name of [...names,"channelCount","channelCountMode","channelInterpretation"]){
        if(opts[name]===undefined)continue;
        if(node[name] instanceof AudioParam)node[name].value=opts[name];
        else node[name]=opts[name];
    }
}
function field(cls,name,op,kind="number"){
    const choices=Array.isArray(kind);
    Object.defineProperty(cls.prototype,name,{
        get(){
            const n=(kind==="double"?audioTime:kind==="float"?audioFloat:audio)(op,this.id);
            return choices?kind[n]:kind==="boolean"?!!n:n;
        },
        set(value){
            if(choices&&!kind.includes(value))throw new TypeError("Unknown "+name);
            audio(op+1,this.id,choices?kind.indexOf(value):kind==="double"?f64(value):Number(value));
        }
    });
}
field(AudioNode,"channelCount",41);
field(AudioNode,"channelCountMode",43,["max","clamped-max","explicit"]);
field(AudioNode,"channelInterpretation",45,["speakers","discrete"]);
field(AudioParam,"automationRate",53,["a-rate","k-rate"]);
field(AudioBufferSourceNode,"loopStart",69,"double");
field(AudioBufferSourceNode,"loopEnd",71,"double");
Object.defineProperty(AudioNode.prototype,"maxChannelCount",{get(){return audio(47,this.id);}});
function waveArgs(ctx,opts,fn){
    const real=Float32Array.from(opts.real),imag=Float32Array.from(opts.imag);
    if(real.length!==imag.length)throw new RangeError("Different periodic wave lengths");
    return temporary(()=>fn(ctx.id,copy(real),copy(imag),real.length,+!!opts.disableNormalization));
}
class PeriodicWave {
    constructor(ctx,opts,token,id){
        this.id=token===preparedContext?id:waveArgs(ctx,opts,(...a)=>audio(16,...a));
        if(!this.id)throw failure(3,"periodic wave");
        trackAudio(this);
    }
    release(){releaseAudio(this);}
}
class ConstantSourceNode extends AudioScheduledSourceNode {
    constructor(ctx,opts={}){super(ctx,audio(22,ctx.id));params(this,75,"offset");setup(this,opts,["offset"]);}
}
class ChannelMergerNode extends AudioNode {
    constructor(ctx,opts={}){super(ctx,audio(20,ctx.id,opts.numberOfInputs??6));setup(this,opts,[]);}
}
class ChannelSplitterNode extends AudioNode {
    constructor(ctx,opts={}){super(ctx,audio(21,ctx.id,opts.numberOfOutputs??6));setup(this,opts,[]);}
}
class DelayNode extends AudioNode {
    constructor(ctx,opts={}){super(ctx,audio(24,ctx.id,f64(opts.maxDelayTime??1)));params(this,83,"delayTime");setup(this,opts,["delayTime"]);}
}
class StereoPannerNode extends AudioNode {
    constructor(ctx,opts={}){super(ctx,audio(30,ctx.id));params(this,82,"pan");setup(this,opts,["pan"]);}
}
class PannerNode extends AudioNode {
    constructor(ctx,opts={}){
        super(ctx,audio(29,ctx.id));
        const axes="positionX positionY positionZ orientationX orientationY orientationZ";
        params(this,98,axes);
        setup(this,opts,[...axes.split(" "),"panningModel","distanceModel",...distanceFields]);
    }
    setPosition(x,y,z){this.positionX.value=x;this.positionY.value=y;this.positionZ.value=z;}
    setOrientation(x,y,z){this.orientationX.value=x;this.orientationY.value=y;this.orientationZ.value=z;}
}
const distanceFields=["refDistance","maxDistance","rolloffFactor","coneInnerAngle","coneOuterAngle","coneOuterGain"];
distanceFields.forEach((name,i)=>field(PannerNode,name,108+i*2,"double"));
field(PannerNode,"distanceModel",106,["linear","inverse","exponential"]);
field(PannerNode,"panningModel",104,["equalpower","HRTF"]);
class DynamicsCompressorNode extends AudioNode {
    constructor(ctx,opts={}){
        super(ctx,audio(25,ctx.id));
        params(this,92,"threshold knee ratio attack release");
        setup(this,opts,["threshold","knee","ratio","attack","release"]);
    }
    get reduction(){return audioFloat(97,this.id);}
    dispose(){releaseAudio(this);}
}
class FilterNode extends AudioNode {
    getFrequencyResponse(hz,magnitude,phase){
        if(![hz,magnitude,phase].every(a=>a instanceof Float32Array&&a.length===hz.length))
            throw TypeError("Three equal Float32Array lengths required");
        temporary(()=>{
            const m=alloc(hz.byteLength),p=alloc(hz.byteLength);
            audio(this instanceof IIRFilterNode?91:90,this.id,copy(hz),m,p,hz.length);
            magnitude.set(new Float32Array(memory.buffer,m,hz.length));
            phase.set(new Float32Array(memory.buffer,p,hz.length));
        });
    }
}
class BiquadFilterNode extends FilterNode {
    constructor(ctx,opts={}){
        super(ctx,audio(18,ctx.id));params(this,84,"frequency detune Q gain");
        setup(this,opts,["type","frequency","detune","Q","gain"]);
    }
}
field(BiquadFilterNode,"type",88,["lowpass","highpass","bandpass","lowshelf","highshelf","peaking","notch","allpass"]);
class IIRFilterNode extends FilterNode {
    constructor(ctx,{feedforward,feedback,...opts}){
        const a=Float64Array.from(feedforward),b=Float64Array.from(feedback);
        super(ctx,temporary(()=>audio(27,ctx.id,copy(a),a.length,copy(b),b.length)));
        setup(this,opts,[]);
    }
}
class ConvolverNode extends AudioNode {
    constructor(ctx,opts={}){
        super(ctx,audio(23,ctx.id));this._buffer=null;
        if(opts.disableNormalization!=null)this.normalize=!opts.disableNormalization;
        setup(this,opts,["buffer"]);
    }
    get buffer(){return this._buffer;}
    set buffer(b){b?.sync();audio(120,this.id,b?.id??0);this._buffer=b;}
    async setBufferAsync(b){b?.sync();await prepare(13,this.id,b?.id??0);this._buffer=b;}
}
field(ConvolverNode,"normalize",121,"boolean");
class WaveShaperNode extends AudioNode {
    constructor(ctx,opts={}){super(ctx,audio(31,ctx.id));this._curve=null;setup(this,opts,["curve","oversample"]);}
    get curve(){return this._curve?.slice()??null;}
    set curve(v){
        this._curve=v==null?null:Float32Array.from(v);
        temporary(()=>audio(123,this.id,this._curve?copy(this._curve):0,this._curve?.length??0));
    }
}
field(WaveShaperNode,"oversample",124,["none","2x","4x"]);
class AnalyserNode extends AudioNode {
    constructor(ctx,opts={}){
        super(ctx,audio(17,ctx.id));setup(this,opts,["fftSize","minDecibels","maxDecibels","smoothingTimeConstant"]);
    }
    get frequencyBinCount(){return audio(128,this.id);}
}
field(AnalyserNode,"fftSize",126);
["minDecibels","maxDecibels","smoothingTimeConstant"].forEach((name,i)=>field(AnalyserNode,name,129+i*2,"double"));
["getFloatFrequencyData","getByteFrequencyData","getFloatTimeDomainData","getByteTimeDomainData"].forEach((name,i)=>{
    AnalyserNode.prototype[name]=function(a){
        if(!(a instanceof (i%2?Uint8Array:Float32Array)))throw TypeError("Wrong analyser array");
        temporary(()=>{const p=alloc(a.byteLength);audio(135+i,this.id,p,a.length);raw(a).set(bytes.subarray(p,p+a.byteLength));});
    };
});
const extraNodes={ConstantSourceNode,ChannelMergerNode,ChannelSplitterNode,DelayNode,StereoPannerNode,PannerNode,
    DynamicsCompressorNode,BiquadFilterNode,IIRFilterNode,ConvolverNode,WaveShaperNode,AnalyserNode};
for(const [name,Class] of Object.entries(extraNodes)){
    const factory="create"+name.slice(0,-4);
    if(!AudioContext.prototype[factory])AudioContext.prototype[factory]=function(){return new Class(this);};
}
if(!isDSP)Object.assign(globalThis,extraNodes,{PeriodicWave,AudioScheduledSourceNode});

// Discover registrations in a separate isolate, then give each live node
// its own isolate and the native mixer's blocking 128-frame port.
class AudioWorklet {
    registry=new Map();
    addModule(url){
        return new Promise((resolve,reject)=>{
            const path=local(url),probe=new MessagePort(bridge("spawn",path,0xffffffff));
            probe.onerror=e=>{e.preventDefault();reject(Error(e.message));};
            probe.onmessage=({data})=>{
                probe.terminate();
                for(const [name,params] of data)this.registry.set(name,{path,params});
                resolve();
            };
            probe.postMessage({probe:true});
        });
    }
}
class AudioWorkletNode extends AudioNode {
    constructor(ctx,name,options={}){
        const entry=ctx.audioWorklet.registry.get(name);
        if(!entry)throw Error("Unknown processor "+name);
        const ni=options.numberOfInputs??1,no=options.numberOfOutputs??1;
        const ic=options.channelCount??2,oc=options.outputChannelCount?.[0]??2;
        if(options.outputChannelCount?.some(c=>c!==oc))throw Error("All outputs must use the same channel count");
        super(ctx,audio(2,ctx.id,ni,no,ic,oc));
        try{
            this.port=new MessagePort(bridge("spawn",entry.path,this.id));
            this.port.onerror=e=>{e.preventDefault();this.dispatchEvent(new Event("processorerror",{message:e.message}));};
            const params={};
            this.parameters=new Map();
            for(const desc of entry.params){
                const cell=new Float32Array(new SharedArrayBuffer(4));
                cell[0]=options.parameterData?.[desc.name]??desc.defaultValue??0;
                params[desc.name]=cell;
                this.parameters.set(desc.name,{...desc,get value(){return cell[0];},set value(v){cell[0]=v;}});
            }
            this.port.postMessage({name,options,id:this.id,ni,no,ic,oc,params});
        }catch(e){this.release();throw e;}
    }
    release(){super.release();this.port?.terminate();}
}
if(isDSP){
    const registry=new Map();
    Object.assign(globalThis,{sampleRate:48000,currentFrame:0,currentTime:0,
        AudioWorkletProcessor:class {constructor(){this.port=parent;}},
        registerProcessor(name,ctor){
            if(registry.has(name)||typeof ctor.prototype.process!=="function")throw TypeError("Invalid processor "+name);
            registry.set(name,ctor);
        }});
    parent.onmessage=({data})=>{
        parent.onmessage=null;
        if(data.probe){
            parent.postMessage(Array.from(registry,([name,ctor])=>[name,ctor.parameterDescriptors??[]]));
            retired=true;return;
        }
        const {name,options,id,ni,no,ic,oc,params}=data;
        const processor=new (registry.get(name))(options);
        const input=alloc(ni*ic*512),output=alloc(no*oc*512),frame=alloc(8);
        const channels=(p,n,c)=>Array.from({length:n},(_,i)=>Array.from({length:c},(_,j)=>
            new Float32Array(memory.buffer,p+(i*c+j)*512,128)));
        const inputs=channels(input,ni,ic),outputs=channels(output,no,oc);
        pumps.push(()=>{
            if(retired||!audio(0,id,input,output,frame)){retired=true;return;}
            globalThis.currentFrame=Number(u64(frame));
            globalThis.currentTime=currentFrame/48000;
            for(const port of outputs)for(const data of port)data.fill(0);
            if(!processor.process(inputs,outputs,params))retired=true;
        });
    };
}else Object.assign(globalThis,{AudioContext,AudioNode,AudioParam,GainNode,OscillatorNode,AudioBufferSourceNode,
    AudioWorkletNode,AudioBuffer});
