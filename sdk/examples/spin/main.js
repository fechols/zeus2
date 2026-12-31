// Reuse the SPIR-V and recorded pipelines of the C cartridge.
await Zeus.startup(async()=>{
    const device=await (await navigator.gpu.requestAdapter()).requestDevice();
    const context=Zeus.canvas.getContext("webgpu"),format="rgba8unorm";
    const shader=async path=>device.createShaderModule({code:await (await fetch(path)).arrayBuffer()});
    await context.configureAsync({device,format});
    const pipeline=await device.createRenderPipelineAsync({layout:"auto",
        vertex:{module:await shader("tri.vert.spv"),buffers:[{arrayStride:20,stepMode:"vertex",attributes:[
            {format:"float32x2",offset:0,shaderLocation:0},{format:"float32x3",offset:8,shaderLocation:1}]}]},
        fragment:{module:await shader("tri.frag.spv"),targets:[{format}]}});
    const vertices=device.createBuffer({size:60,usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST});
    const v=new Float32Array(15);
    addEventListener("resize",()=>{Zeus.canvas.width=innerWidth;Zeus.canvas.height=innerHeight;});
    function frame(ms){
        const target=context.getCurrentTexture(),view=target.createView();
        for(let i=0;i<3;i++){
            const angle=Math.fround(Math.fround(2*Math.PI)*Math.fround(Math.fround(ms%4000/4000)+Math.fround(i/3)));
            v[5*i]=.8*Math.sin(angle)*target.height/target.width;
            v[5*i+1]=.8*Math.cos(angle);v[5*i+2+i]=1;
        }
        device.queue.writeBuffer(vertices,0,v);
        const encoder=device.createCommandEncoder();
        const pass=encoder.beginRenderPass({colorAttachments:[{view,loadOp:"clear",storeOp:"store",clearValue:[0,0,64/255,1]}]});
        pass.setPipeline(pipeline);pass.setVertexBuffer(0,vertices);pass.draw(3);pass.end();
        device.queue.submit([encoder.finish()]);view.release();
        requestAnimationFrame(frame);
    }
    requestAnimationFrame(frame);
});
