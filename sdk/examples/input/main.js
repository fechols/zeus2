for(const name of ["keydown","keyup","pointerdown","pointermove","pointerup","pointercancel","wheel",
    "gamepadconnected","gamepaddisconnected","geometrychange","compositionstart","compositionupdate",
    "compositionend","visibilitychange","pointerlockchange","pointerlockerror","resize"]){
    addEventListener(name,e=>{
        console.log(e.type,e.code??e.pointerType??e.data??e.index??"",e.clientX??e.deltaX??"",e.clientY??e.deltaY??"");
        if(e.type==="keydown"&&e.code==="Escape")Zeus.exit();
    });
}
for(const sensor of [new Accelerometer(),new Gyroscope()]){
    sensor.onreading=()=>console.log(sensor.constructor.name,sensor.x,sensor.y,sensor.z);
    sensor.onerror=e=>console.log("sensor unavailable",e.error);
    sensor.start();
}
const keys=await navigator.keyboard.getLayoutMap();
console.log("Q label",keys.get("KeyQ"));
for(;;){
    const tick=await Zeus.waitInputTick();
    if(!tick)break;
    if(tick.sequence%120n===0n)console.log("tick",Number(tick.sequence),tick.timestamp);
}
