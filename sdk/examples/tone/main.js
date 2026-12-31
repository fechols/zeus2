const context=await Zeus.startup(()=>AudioContext.createAsync());
const osc=context.createOscillator(),gain=context.createGain();
gain.gain.value=.2;
osc.connect(gain).connect(context.destination);
osc.start();
await context.audioWorklet.addModule("tone.js");
const tone=new AudioWorkletNode(context,"tone",{numberOfInputs:0,numberOfOutputs:1,outputChannelCount:[2]});
tone.onprocessorerror=e=>{throw Error(e.message);};
tone.connect(context.destination);
await context.resume();
function frame(ms){
    osc.frequency.setTargetAtTime(440*2**(Math.sin(ms*Math.PI/500)/12),context.currentTime,.01);
    requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
