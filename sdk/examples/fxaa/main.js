// Space changes the comparison, F changes the console scaling filter.
const font={A:0x699f999,B:0xe99e99e,C:0x7888887,E:0xf88e88f,F:0xf88e888,G:0x788b997,
    I:0x7222227,L:0x888888f,N:0x9ddbb99,O:0x6999996,P:0xe99e888,R:0xe99ea99,
    S:0x788611e,T:0x7222222,U:0x9999996,W:0x9999ff9,X:0x9996999,Y:0x9996222,1:0x2622227,"/":0x1122448};
const filters=["","INTEGER","POINT","BILINEAR","BICUBIC","FSR1"];
let mode=0,scaling=2,previousA=false,previousY=false;
function nextFilter(){
    const next=scaling%5+1;
    if(Zeus.setScaling(next))scaling=next;
}
addEventListener("keydown",e=>{
    if(e.repeat)return;
    if(e.code==="Space")mode=(mode+1)%3;
    if(e.code==="KeyF")nextFilter();
});
await Zeus.startup(async()=>{
    const device=await (await navigator.gpu.requestAdapter()).requestDevice();
    const surface=Zeus.canvas.getContext("webgpu"),format="rgba8unorm";
    await surface.configureAsync({device,format});
    const shader=async name=>device.createShaderModule({code:await (await fetch(name+".spv")).arrayBuffer()});
    const vertex={module:await shader("quad.vert")};
    const pipelines=await Promise.all(["scene","resolve","hud"].map(async name=>
        device.createRenderPipelineAsync({layout:"auto",vertex,fragment:{module:await shader(name+".frag"),targets:[{format}]}})));
    const data=new Float32Array(68),labels=new Uint32Array(data.buffer,16);
    const uniforms=device.createBuffer({size:data.byteLength,usage:72});
    const sampler=device.createSampler({minFilter:"linear",magFilter:"linear"});
    function bindings(pipeline,input){
        const entries=[{binding:0,resource:{buffer:uniforms,size:data.byteLength}}];
        if(input)entries.push({binding:1,resource:input},{binding:2,resource:sampler});
        return device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries});
    }
    const groups=[bindings(pipelines[0]),null,bindings(pipelines[2])];
    let world;
    function resize(){
        Zeus.canvas.width=innerWidth;Zeus.canvas.height=innerHeight;
        groups[1]?.release();world?.release();
        world=device.createTexture({size:[innerWidth,innerHeight],format,usage:20}).createView();
        groups[1]=bindings(pipelines[1],world);
    }
    resize();addEventListener("resize",resize);
    function frame(ms){
        const pads=navigator.getGamepads();
        const a=pads.some(p=>p?.buttons[0].pressed),y=pads.some(p=>p?.buttons[3].pressed);
        if(a&&!previousA)mode=(mode+1)%3;
        if(y&&!previousY)nextFilter();
        previousA=a;previousY=y;
        data.set([innerWidth,innerHeight,ms/1000,mode]);
        labels.fill(0);
        ["RAW","FXAA","SPACE/A  FXAA","F/Y  "+filters[scaling]].forEach((text,row)=>{
            for(let j=0;j<text.length;j++)labels[row*16+j]=font[text[j]]??0;
        });
        device.queue.writeBuffer(uniforms,0,data);
        const view=surface.getCurrentTexture().createView(),encoder=device.createCommandEncoder();
        for(let i=0;i<3;i++){
            const pass=encoder.beginRenderPass({colorAttachments:[{
                view:i?view:world,loadOp:i===2?"load":"clear",storeOp:"store",clearValue:[0,0,0,1]}]});
            pass.setPipeline(pipelines[i]);pass.setBindGroup(0,groups[i]);pass.draw(3);pass.end();
        }
        device.queue.submit([encoder.finish()]);view.release();requestAnimationFrame(frame);
    }
    requestAnimationFrame(frame);
});
