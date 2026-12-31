import {AV1Reader} from "zeus:av1";
import {display} from "./quad.js";
const {reader,screen}=await Zeus.startup(async()=>{
    const reader=await AV1Reader.open("clip.webm");
    const {codedWidth,codedHeight}=reader.config;
    const screen=await display((device,format)=>device.createTexture({
        format,size:[codedWidth,codedHeight],usage:GPUTextureUsage.COPY_DST|GPUTextureUsage.TEXTURE_BINDING}));
    return {reader,screen};
});
const decoder=VideoDecoder.createQueued();
let paused=false,seek=null,clock=0,previous=0,button=false,drained=false;
let frame=null,uploading=false,feeding=false;
addEventListener("keydown",e=>{
    if(e.code==="Space"&&!e.repeat)paused=!paused;
    if(e.code==="ArrowLeft"||e.code==="ArrowRight")seek=Math.max(0,clock+(e.code==="ArrowLeft"?-1:1)*1e6);
});
async function feed(){
    if(feeding)return;
    feeding=true;
    try{
        if(seek!==null){
            const target=seek;seek=null;
            frame?.close();frame=null;
            decoder.reset();clock=await reader.seek(target);decoder.configure(reader.config);drained=false;
        }
        while(!drained&&decoder.decodeQueueSize<4){
            const chunk=await reader.read();
            if(!chunk){await decoder.flush();drained=true;break;}
            decoder.decode(chunk);
        }
    }finally{feeding=false;}
}
function tick(ms){
    const pressed=!!navigator.getGamepads()[0]?.buttons[0].pressed;
    if(pressed&&!button)paused=!paused;
    button=pressed;
    if(!paused)clock+=(ms-previous)*1000;
    previous=ms;
    if(!paused||seek!==null){
        if(seek!==null||!frame)feed();
        if(!uploading&&!feeding){
            frame??=decoder.nextFrame();
            if(frame&&frame.timestamp<=clock){
                uploading=true;
                const ready=frame;frame=null;
                ready.copyToTexture(screen.device.queue,{texture:screen.texture})
                    .finally(()=>{ready.close();uploading=false;});
            }else if(!frame&&drained)seek=0;
        }
    }
    screen.draw();requestAnimationFrame(tick);
}
decoder.configure(reader.config);
await feed();
requestAnimationFrame(tick);
