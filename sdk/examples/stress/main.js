// Two indexed passes with dynamic uniform offsets, four workers and live audio.
const loads=[250,1000,2500,5000],format="rgba8unorm-srgb";
const state=new Int32Array(new SharedArrayBuffer(20)),workers=[];
const objects=new Float32Array(5000*64),uniform=new Float32Array(36);
let level=1,wanted=0,depth;
function matrix(out,offset,lens,eye){
    const d=Math.hypot(...eye),[x,y,z]=eye.map(v=>-v/d),sl=Math.hypot(x,z);
    const a=-z/sl,b=x/sl;
    const view=[a,-b*y,-x,0,0,b*x-a*z,-y,0,b,a*y,-z,0,0,0,-d,1];
    for(let i=0;i<16;i++){
        let value=0;
        for(let k=0;k<4;k++)value+=lens[4*k+i%4]*view[4*Math.floor(i/4)+k];
        out[offset+i]=value;
    }
}
function update(ms,count){
    const t=ms/1000,side=Math.ceil(Math.sqrt(count)),reach=side*1.25+2;
    for(let i=0;i<count;i++){
        const angle=i?t+i:0,c=Math.cos(angle),s=Math.sin(angle);
        const x=(i%side)*2.5-reach+3.25,z=Math.floor(i/side)*2.5-reach+3.25;
        const sx=i?1:reach*2,sy=i?1:.2;
        objects.set([c*sx,0,-s*sx,0,0,sy,0,0,s*sx,0,c*sx,0,i?x:0,i?1+.5*Math.sin(t*2+i):-.1,i?z:0,1,
            i ? .6+.4*Math.sin(i):.5,i ? .6+.4*Math.sin(i*1.7):.55,i ? .6+.4*Math.sin(i*2.9):.5,1],i*64);
    }
    const sun=[.37,.84,.4],far=reach*4,f=1/Math.tan(.4),r=reach*1.5,clip=far/(1-far);
    matrix(uniform,0,[f*Zeus.canvas.height/Zeus.canvas.width,0,0,0,0,f,0,0,0,0,clip,-1,0,0,clip,0],
        [reach*1.1*Math.sin(t*.1),reach*.7,reach*1.1*Math.cos(t*.1)]);
    matrix(uniform,16,[1/r,0,0,0,0,1/r,0,0,0,0,-1/far,0,0,0,0,1],sun.map(v=>v*reach*2));
    uniform.set(sun,32);
}
await Zeus.startup(async()=>{
    const adapter=await navigator.gpu.requestAdapter();
    const device=await adapter.requestDevice({requiredFeatures:[...adapter.features].filter(s=>s.startsWith("texture-compression-"))});
    const surface=Zeus.canvas.getContext("webgpu");
    const depthMap=(width,height)=>device.createTexture({size:[width,height],usage:20,format:"depth32float"}).createView();
    async function configure(h){
        Zeus.canvas.height=h;Zeus.canvas.width=Math.round(h*innerWidth/innerHeight);
        await surface.configureAsync({device,format});
        depth?.release();depth=depthMap(Zeus.canvas.width,h);
    }
    await configure(innerHeight);
    const shadow=depthMap(2048,2048);
    const corners=new Float32Array(24*8),order=new Uint16Array(36);
    for(let face=0;face<6;face++){
        const axis=face>>1,out=face%2?-1:1;
        for(let i=0;i<4;i++){
            const c=corners.subarray((4*face+i)*8);
            c[6]=+(i===1||i===2);c[7]=+(i>=2);c[axis]=out*.5;
            c[(axis+1)%3]=(c[6]-.5)*out;c[(axis+2)%3]=c[7]-.5;c[3+axis]=out;
        }
        order.set([0,1,2,0,2,3].map(i=>face*4+i),face*6);
    }
    function buffer(data,usage,fill=true){
        const b=device.createBuffer({size:data.byteLength,usage:usage|8});
        if(fill)device.queue.writeBuffer(b,0,data);
        return b;
    }
    const vertices=buffer(corners,32),indices=buffer(order,16);
    const frameBuffer=buffer(uniform,64,false),objectBuffer=buffer(objects,64,false);
    const layout=entries=>device.createBindGroupLayout({entries:entries.map((v,binding)=>({binding,visibility:3,...v}))});
    const layouts=[layout([{buffer:{type:"uniform"}},{buffer:{type:"uniform",hasDynamicOffset:true}}]),
        layout([{texture:{sampleType:"float",viewDimension:"2d"}},{sampler:{type:"filtering"}},
            {texture:{sampleType:"depth",viewDimension:"2d"}},{sampler:{type:"comparison"}}])];
    const group=(i,entries)=>device.createBindGroup({layout:layouts[i],entries:entries.map((resource,binding)=>({binding,resource}))});
    const uniforms=group(0,[{buffer:frameBuffer,size:144},{buffer:objectBuffer,size:80}]);
    const filter={minFilter:"linear",magFilter:"linear"};
    const textures=group(1,[(await Zeus.texture.load(device,"picture.ktx2")).createView(),
        device.createSampler({...filter,mipmapFilter:"linear"}),shadow,device.createSampler({...filter,compare:"less"})]);
    const attrs=["float32x3","float32x3","float32x2"].map((format,i)=>({format,offset:i*12,shaderLocation:i}));
    const shader=async name=>device.createShaderModule({code:await (await fetch(name+".spv")).arrayBuffer()});
    const pipelines=await Promise.all([0,1].map(async i=>device.createRenderPipelineAsync({
        layout:device.createPipelineLayout({bindGroupLayouts:layouts.slice(0,i+1)}),
        vertex:{module:await shader(i?"scene.vert":"shadow.vert"),
            buffers:[{arrayStride:32,stepMode:"vertex",attributes:attrs.slice(0,i?3:1)}]},
        primitive:{cullMode:"back"},
        depthStencil:{format:"depth32float",depthWriteEnabled:true,depthCompare:"less"},
        fragment:i?{module:await shader("scene.frag"),targets:[{format}]}:undefined
    })));
    await Promise.all(Array.from({length:4},(_,id)=>new Promise((resolve,reject)=>{
        const worker=new Worker("worker.js",{type:"module"});
        worker.onmessage=resolve;worker.onerror=reject;
        workers.push(worker);worker.postMessage({id,state});
    })));
    const audio=new AudioContext(),voices=[];
    for(let i=0;i<16;i++){
        const osc=audio.createOscillator(),gain=audio.createGain();
        osc.type=["sine","square","sawtooth","triangle"][i%4];osc.frequency.value=110*2**(i/4);gain.gain.value=.01;
        osc.connect(gain).connect(audio.destination);osc.start();voices.push(osc,gain);
    }
    await audio.audioWorklet.addModule("tone.js");
    const worklet=new AudioWorkletNode(audio,"tone",{numberOfInputs:0,numberOfOutputs:1,outputChannelCount:[2]});
    const gain=audio.createGain();gain.gain.value=.5;
    worklet.connect(gain).connect(audio.destination);
    addEventListener("keydown",e=>{
        const k=Number(e.code.replace("Digit",""));
        if(k>=1&&k<=4)level=k;
        if(k>=5&&k<=7)wanted=[540,720,1080][k-5];
    });
    addEventListener("resize",()=>wanted=Zeus.canvas.height);
    function draw(encoder,i,view,count){
        const pass=encoder.beginRenderPass({
            colorAttachments:i?[{view,loadOp:"clear",storeOp:"store",clearValue:[.02,.03,.08,1]}]:[],
            depthStencilAttachment:{view:i?depth:shadow,depthLoadOp:"clear",depthStoreOp:i?"discard":"store",depthClearValue:1}});
        pass.setPipeline(pipelines[i]);pass.setVertexBuffer(0,vertices);pass.setIndexBuffer(indices,"uint16");
        if(i)pass.setBindGroup(1,textures);
        for(let n=0;n<count;n++){pass.setBindGroup(0,uniforms,[n*256]);pass.drawIndexed(36);}
        pass.end();
    }
    // The worker checksum is independent of the camera. Start the first
    // batch here, then consume one complete batch per image. The main
    // isolate stays responsive even on hosts where Workers take longer.
    function startBatch(){
        Atomics.store(state,0,workers.length);
        for(const worker of workers)worker.postMessage(null);
    }
    startBatch();
    async function frame(ms){
        if(Atomics.load(state,0)!==0){requestAnimationFrame(frame);return;}
        for(const pad of navigator.getGamepads())if(pad)for(let i=0;i<4;i++)if(pad.buttons[i].pressed)level=i+1;
        if(wanted){const h=wanted;wanted=0;await configure(h);}
        const count=loads[level-1];
        startBatch();
        update(ms,count);
        device.queue.writeBuffer(frameBuffer,0,uniform);
        device.queue.writeBuffer(objectBuffer,0,objects,0,count*64);
        const encoder=device.createCommandEncoder(),view=surface.getCurrentTexture().createView();
        draw(encoder,0,null,count);draw(encoder,1,view,count);
        device.queue.submit([encoder.finish()]);view.release();
        requestAnimationFrame(frame);
    }
    addEventListener("pagehide",()=>{for(const w of workers)w.terminate();for(const node of voices)node.dispose();});
    requestAnimationFrame(frame);
});
