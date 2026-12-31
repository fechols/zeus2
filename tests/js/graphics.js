const adapter = await navigator.gpu.requestAdapter();
const device = await adapter.requestDevice();
const format = navigator.gpu.getPreferredCanvasFormat();
const target = Zeus.canvas.getContext("webgpu");
target.configure({device, format});

async function shader(path) {
    const code = await (await fetch(path)).arrayBuffer();
    return device.createShaderModule({code});
}
const pipeline = await device.createRenderPipelineAsync({
    layout: "auto",
    vertex: {
        module: await shader("tri.vert.spv"),
        buffers: [{arrayStride:20, stepMode:"vertex", attributes:[
            {shaderLocation:0, offset:0, format:"float32x2"},
            {shaderLocation:1, offset:8, format:"float32x3"}
        ]}]
    },
    fragment: {module:await shader("tri.frag.spv"), targets:[{format}]}
});
const vertices = device.createBuffer({size:60, usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST});
device.queue.writeBuffer(vertices, 0, new Float32Array([0,0.8,1,0,0, -0.5,-0.4,0,1,0, 0.5,-0.4,0,0,1]));

let frames = 0;
function frame() {
    if (++frames === 16) { Zeus.exit(); return; }
    const encoder = device.createCommandEncoder();
    const view = target.getCurrentTexture().createView();
    const pass = encoder.beginRenderPass({colorAttachments:[{
        view, clearValue:[0.05,0.1,0.15,1], loadOp:"clear", storeOp:"store"
    }]});
    pass.setPipeline(pipeline);
    pass.setVertexBuffer(0, vertices);
    pass.draw(3);
    pass.end();
    device.queue.submit([encoder.finish()]);
    view.release();
    requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
console.log("JS pipeline ready");
