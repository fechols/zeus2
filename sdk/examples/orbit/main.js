// A short burst of noise circles the listener horizontally, then vertically.
const ctx=new AudioContext();
const buffer=ctx.createBuffer(1,12000,48000),tick=buffer.getChannelData(0);
for(let i=0,level=.5;i<tick.length;i++,level*=.9993)tick[i]=level*(Math.random()*2-1);
const source=ctx.createBufferSource(),pan=ctx.createPanner();
source.buffer=buffer;source.loop=true;pan.panningModel="HRTF";
pan.positionZ.value=-2;
source.connect(pan).connect(ctx.destination);source.start();
function frame(ms){
    const angle=(ms%8000)*2*Math.PI/8000,vertical=Math.floor(ms/8000)%2;
    pan.setPosition(vertical?0:2*Math.sin(angle),vertical?2*Math.sin(angle):0,-2*Math.cos(angle));
    requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
