const adapter = await navigator.gpu.requestAdapter();
const device = await adapter.requestDevice();
const screen = Zeus.canvas.getContext("webgpu");
screen.configure({device, format: navigator.gpu.getPreferredCanvasFormat()});

function frame(ms) {
    const x = 640 + Math.sin(ms / 550) * 240;
    const encoder = device.createCommandEncoder();
    const batch = Zeus.vector.begin(0x081527ff);
    batch.line(x + 32, 220, x - 52, 376, 22, 0x60e2ffff);
    batch.line(x - 52, 376, x + 52, 344, 22, 0x60e2ffff);
    batch.line(x + 52, 344, x - 32, 500, 22, 0x60e2ffff);
    batch.encode(encoder, screen.getCurrentTexture());
    device.queue.submit([encoder.finish()]);
    requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
