// Rank zero processes 120 Hz input independently of presentation on rank one.
const m=Zeus.mpi,keys=new Set(),state=new Float64Array(4);
function integrate(tick){
    for(const e of tick.events){
        if(e.type==="keydown")keys.add(e.code);
        if(e.type==="keyup")keys.delete(e.code);
    }
    const pad=tick.gamepads[0],held=i=>Number(pad?.buttons[i]?.pressed??false);
    let x=(pad?.axes[0]??0)+keys.has("ArrowRight")-keys.has("ArrowLeft")+held(15)-held(14);
    let y=(pad?.axes[1]??0)+keys.has("ArrowDown")-keys.has("ArrowUp")+held(13)-held(12);
    if(Zeus.attract()){x=.84*Math.sin(tick.timestamp*.0014);y=.42*Math.cos(tick.timestamp*.0011);}
    state[2]+=(9*x-5*state[2]-8*state[0])/120;
    state[3]+=(4*y-5*state[3]-8*state[1])/120;
    state[0]+=state[2]/120;state[1]+=state[3]/120;
}
if(m.rank>1)m.finalize();
else if(!m.rank&&m.size>1){
    m.setFrameRank(1);
    for(;;){
        const tick=await Zeus.waitInputTick();
        if(!tick)break;
        integrate(tick);
        try{m.trySend(1,7,state);}catch(e){if(e.code==="CLOSED")break;throw e;}
    }
    m.finalize();
}else{
    const W=320,H=180,pixels=new Uint32Array(W*H);
    const {device,surface}=await Zeus.startup(async()=>{
        const device=await (await navigator.gpu.requestAdapter()).requestDevice();
        Zeus.canvas.width=W;Zeus.canvas.height=H;
        const surface=Zeus.canvas.getContext("webgpu");
        surface.configure({device,format:"rgba8unorm",usage:GPUTextureUsage.COPY_DST});
        return {device,surface};
    });
    function draw(){
        if(m.size===1){
            let tick;
            while((tick=Zeus.readInputTick()))integrate(tick);
        }else while(m.tryRecv(0,7,state)){}
        const s=Math.sin(state[0]),c=Math.cos(state[0]);
        for(let j=0;j<H;j++)for(let i=0;i<W;i++){
            const x=i-W/2,y=j-H/2,r=x*x+y*y;
            let color=r<79*79?0xff625241:0xff241a12;
            if(r<=76*76){
                const u=c*x-s*y,v=s*x+c*y+100*state[1];
                color=v<0?0xffbd7523:0xff245c94;
                if(Math.abs(v)<1||Math.abs(u)<16&&Math.abs(v-16*Math.round(v/16))<1)color=0xfff8fafa;
            }
            if((Math.abs(y)<2&&Math.abs(x)>=9&&Math.abs(x)<=46)||(Math.abs(x)===9&&y>=0&&y<9)
                ||r<9||(y< -77&&y> -87&&Math.abs(x)<=-y-78))color=0xff15caff;
            pixels[j*W+i]=color;
        }
        for(let mark=-5;mark<=5;mark++){
            const a=mark*(3.14159265/12)-state[0];
            const dx=Math.fround(Math.sin(a)),dy=Math.fround(-Math.cos(a));
            for(let r=mark%2?70:66;r<75;r++){
                const at=Math.trunc(Math.fround(H/2+Math.fround(r*dy)))*W+
                    Math.trunc(Math.fround(W/2+Math.fround(r*dx)));
                pixels[at]=pixels[at+1]=0xfff8fafa;
            }
        }
        device.queue.writeTexture({texture:surface.getCurrentTexture()},pixels,{bytesPerRow:W*4,rowsPerImage:H},[W,H]);
        device.queue.submit([]);requestAnimationFrame(draw);
    }
    requestAnimationFrame(draw);
}
