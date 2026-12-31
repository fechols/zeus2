// The airship scene from Ionwake, combining compiled drawings and live paths.
const {device,surface,scenes}=await Zeus.startup(async()=>{
    const device=await (await navigator.gpu.requestAdapter()).requestDevice();
    const surface=Zeus.canvas.getContext("webgpu");
    await surface.configureAsync({device,format:"rgba8unorm"});
    Zeus.vector.prepare();
    const scenes={};
    for(const name of ["sky","cloud","ridge","lake","airship","pine"]){
        scenes[name]=Zeus.vector.fromFile(await (await fetch(name+".zvg")).arrayBuffer());
        if(!scenes[name])throw Error(name);
    }
    return {device,surface,scenes};
});
const {sky,cloud,ridge,lake,airship,pine}=scenes;
const rotor=Zeus.vector.findPart(airship,"rotor");
function frame(ms){
    const t=ms/1000,b=Zeus.vector.begin(0x0b112cff);
    b.draw(sky,0,0);
    for(let i=0;i<8;i++)b.draw(cloud,(181*i+40+7*t)%1720-340,89+97*i%240,0,.5+.15*(i%5),0xfff4dd99);
    for(let i=0;i<3;i++)b.draw(ridge,i*800-t*9%800,191,0,1,0xffd7d9ff);
    for(let i=0;i<4;i++)b.draw(ridge,i*640-(t*19+217)%640,273,0,.8,0x99c4eaff);
    b.draw(lake,0,444);
    for(let i=0;i<60;i++){
        const x=330+i*233%761+12*Math.sin(t*1.4+i),y=469+i*43%200;
        b.line(x,y,x+10+8*Math.cos(t+i),y,1.5,0xffc3949f);
    }
    for(let i=0;i<12;i++){
        const x=800+(i*73+t*13)%490,y=175+i*31%70,d=5*Math.sin(t*3+i);
        b.bezier(x-8,y+d,x-3,y-3,x-1,y,x,y+2,1.6,0x492b46ff);
        b.bezier(x,y+2,x+2,y,x+3,y-3,x+8,y+d,1.6,0x492b46ff);
    }
    const c=Math.cos(t*8),s=Math.sin(t*8);
    b.part(airship,rotor,[c,s,-s,c,120-120*c+199*s,199-120*s-199*c]);
    b.draw(airship,228+94*Math.sin(t*.46),154+34*Math.sin(t*.9),.035*Math.sin(t),1.09);
    for(let i=0;i<66;i++){
        const x=i*22-t*38%22-46,h=99+35*Math.cos(x*.004+t*.16)+12*Math.cos(x*.08+3.04*t);
        b.draw(pine,x,738-h,0,h/180,0x99bdcfff);
    }
    for(let i=0;i<30;i++){
        const x=i*50-t*98%50-100,h=228-136*Math.sin((x+58)*.0024)+22*Math.cos((x+98*t)*.047);
        b.draw(pine,x,761-h,0,h/180,0x4a6078ff);
    }
    const encoder=device.createCommandEncoder();
    b.encode(encoder,surface.getCurrentTexture());
    device.queue.submit([encoder.finish()]);
    requestAnimationFrame(frame);
}
requestAnimationFrame(frame);
