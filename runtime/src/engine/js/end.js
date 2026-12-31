const names=" keydown keyup pointerdown pointermove pointerup pointercancel wheel gamepadconnected gamepaddisconnected compositionstart compositionupdate compositionend geometrychange visibilitychange pagehide sensoractivate sensorreading sensorerror pointerlockchange pointerlockerror resize".split(" ");
// Physical key numbers follow the USB usage IDs in web.h.
const keyCodes=Array(4);
keyCodes.push(..."KeyA KeyB KeyC KeyD KeyE KeyF KeyG KeyH KeyI KeyJ".split(" "));
keyCodes.push(..."KeyK KeyL KeyM KeyN KeyO KeyP KeyQ KeyR KeyS KeyT".split(" "));
keyCodes.push(..."KeyU KeyV KeyW KeyX KeyY KeyZ Digit1 Digit2 Digit3 Digit4".split(" "));
keyCodes.push(..."Digit5 Digit6 Digit7 Digit8 Digit9 Digit0 Enter Escape Backspace Tab".split(" "));
keyCodes.push(..."Space Minus Equal BracketLeft BracketRight Backslash IntlHash Semicolon Quote Backquote".split(" "));
keyCodes.push(..."Comma Period Slash CapsLock F1 F2 F3 F4 F5 F6".split(" "));
keyCodes.push(..."F7 F8 F9 F10 F11 F12 PrintScreen ScrollLock Pause Insert".split(" "));
keyCodes.push(..."Home PageUp Delete End PageDown ArrowRight ArrowLeft ArrowDown ArrowUp NumLock".split(" "));
keyCodes.push(..."NumpadDivide NumpadMultiply NumpadSubtract NumpadAdd NumpadEnter Numpad1 Numpad2 Numpad3 Numpad4 Numpad5".split(" "));
keyCodes.push(..."Numpad6 Numpad7 Numpad8 Numpad9 Numpad0 NumpadDecimal IntlBackslash ContextMenu".split(" "));
keyCodes.length=224;
keyCodes.push(..."ControlLeft ShiftLeft AltLeft MetaLeft ControlRight ShiftRight AltRight MetaRight".split(" "));
function eventAt(p){
    const type=names[u32(p)];
    if(!type)return null;
    const mods=u32(p+4),code=keyCodes[u32(p+8)]??"Unidentified";
    const e=new Event(type,{code,key:text(p+13,20).split("\0")[0]||code,repeat:!!bytes[p+12],
        shiftKey:!!(mods&1),ctrlKey:!!(mods&2),altKey:!!(mods&4),metaKey:!!(mods&8),
        pointerType:["mouse","touch","pen"][bytes[p+12]],isPrimary:!!bytes[p+13],
        pressure:view.getFloat32(p+16,true),movementX:view.getFloat32(p+28,true),movementY:view.getFloat32(p+32,true),
        clientX:view.getFloat64(p+40,true),clientY:view.getFloat64(p+48,true),buttons:bytes[p+15],
        button:view.getInt8(p+14),pointerId:view.getInt32(p+8,true),width:view.getFloat32(p+20,true),height:view.getFloat32(p+24,true),deltaX:view.getFloat64(p+8,true),deltaY:view.getFloat64(p+16,true)});
    if(type==="geometrychange")e.boundingRect={x:view.getFloat64(p+8,true),y:view.getFloat64(p+16,true),
        width:view.getFloat64(p+24,true),height:view.getFloat64(p+32,true)};
    if(type.startsWith("sensor")){
        e.sensorType=u32(p+8);e.reading=reading(p+16);
        if(u32(p+12))e.error=failure(u32(p+12),"sensor");
    }
    if(type==="pointerlockchange")e.locked=!!bytes[p+8];
    if(type.startsWith("composition"))e.data=text(p+8,56).split("\0")[0];
    if(type.startsWith("gamepad")){e.index=u32(p+8);e.gamepad=getGamepads()[e.index];}
    return e;
}
zeus.createInputReader=()=>{
    let cursor=0n;
    const read=()=>temporary(()=>{
    const p=alloc(1624+512*64);
    put64(p,cursor);
    if(!web.input_tick(p,0))return null;
    cursor=u64(p);
    const sensors=Array.from({length:2},(_,i)=>{
        const q=p+1552+i*32;
        return {x:view.getFloat64(q,true),y:view.getFloat64(q+8,true),z:view.getFloat64(q+16,true),
            timestamp:view.getFloat64(q+24,true)};
    });
    return {sequence:cursor,timestamp:view.getFloat64(p+8,true),gamepads:padsAt(p+16),sensors,
        events:Array.from({length:u32(p+1616)},(_,i)=>eventAt(p+1624+i*64))};
    });
    return {read,wait:({signal}={})=>until(()=>read()??undefined,signal,true)};
};
const defaultReader=zeus.createInputReader();
zeus.readInputTick=defaultReader.read;
zeus.waitInputTick=defaultReader.wait;
function input(){
    temporary(()=>{
        const p=alloc(64);
        for(let i=0;i<1024&&web.event(p);i++){
            const e=eventAt(p);
            if(!e)continue;
            const type=e.type;
            if(type==="pagehide")closing=true;
            if(type.startsWith("sensor"))deliverSensor(e);
            if(type==="geometrychange"){
                navigator.virtualKeyboard.boundingRect=e.boundingRect;
                navigator.virtualKeyboard.dispatchEvent(new Event(type,{boundingRect:e.boundingRect}));
            }
            if(type==="resize"){globalThis.innerWidth=web.inner(0);globalThis.innerHeight=web.inner(1);}
            if(type==="pointerlockchange")document.pointerLockElement=bytes[p+8]?canvas:null;
            if(type.startsWith("pointer")||type==="wheel")canvas.dispatchEvent(e);
            if(type==="visibilitychange"||type.startsWith("pointerlock"))document.dispatchEvent(e);
            windowEvents.dispatchEvent(e);
            globalThis["on"+type]?.(e);
        }
    });
}
function pump(){
    for(const f of pumps)f();
    const time=performance.now();
    for(const [id,t] of [...timers])if(t.at<=time&&timers.has(id)){
        if(t.repeat)t.at=time+t.ms;else timers.delete(id);
        t.fn(...t.args);
    }
}
return {
    __three:threeBridge,
    main(){},__web_active:()=>+!retired,
    __web_start(){startupCalled=true;return starting;},
    __web_pending:()=>pending.size+decodes.size+pendingGPU.size+resizeJobs,
    __web_pump(){pump();return starting;},
    __web_frame(ms){
        now=ms;
        if(!isWorker&&!isDSP)input();
        pump();
        if(!closing&&!retired){
            for(const [id,fn] of [...raf])if(raf.delete(id))fn(ms);
            present();
        }
        if(retired&&!turbo&&!isWorker&&!isDSP)web.close();
        return +retired;
    }
};
})
