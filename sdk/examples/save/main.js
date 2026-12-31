const saves=Zeus.saves;
const progress=await Zeus.startup(async()=>{
    try{return JSON.parse(new TextDecoder().decode(await saves.read("progress.json")));}
    catch(e){if(e.code!==2)throw e;return {version:1,runs:0,seconds:0};}
});
progress.runs++;
console.log("Run",progress.runs);
let last=0;
async function checkpoint(){
    await saves.write("progress.json",JSON.stringify(progress));
    console.log("Saved",progress.seconds);
}
addEventListener("pagehide",checkpoint);
function frame(ms){
    progress.seconds+=(ms-last)/1000;last=ms;
    requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
await checkpoint();
