// Shared by Texture and Video. Both carts already declare their own shaders.
export async function display(create){
    const adapter=await navigator.gpu.requestAdapter();
    const requiredFeatures=[...adapter.features].filter(f=>f.startsWith("texture-compression-"));
    const device=await adapter.requestDevice({requiredFeatures});
    const context=Zeus.canvas.getContext("webgpu"),format="rgba8unorm-srgb";
    Zeus.canvas.width=1280;Zeus.canvas.height=720;
    await context.configureAsync({device,format});
    const shader=async name=>device.createShaderModule({code:await (await fetch(name)).arrayBuffer()});
    const pipeline=await device.createRenderPipelineAsync({layout:"auto",
        vertex:{module:await shader("quad.vert.spv")},
        fragment:{module:await shader("quad.frag.spv"),targets:[{format}]}});
    const texture=await create(device,format);
    const group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[
        {binding:0,resource:texture.createView()},
        {binding:1,resource:device.createSampler({minFilter:"linear",magFilter:"linear",mipmapFilter:"linear"})}
    ]});
    return {device,texture,draw(){
        const view=context.getCurrentTexture().createView();
        const encoder=device.createCommandEncoder();
        const pass=encoder.beginRenderPass({colorAttachments:[{view,loadOp:"clear",storeOp:"store",clearValue:[0,0,0,0]}]});
        pass.setPipeline(pipeline);pass.setBindGroup(0,group);pass.draw(3);pass.end();
        device.queue.submit([encoder.finish()]);view.release();
    }};
}
