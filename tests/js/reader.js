import { AV1Reader } from "zeus:av1";
const check=(ok,msg)=>{if(!ok)throw Error(msg);};
const device=await (await navigator.gpu.requestAdapter()).requestDevice();
const files=["clip.webm","clip.ivf","clip.mp4","fragment.mp4"];
for(const name of files){
    if(!(await fetch(name)).ok)continue;
    const reader=await AV1Reader.open(name);
    check(reader.length>1&&reader.config.codec.startsWith("av01."),"index");
    const dec=VideoDecoder.createQueued();
    dec.configure(reader.config);
    const waiting=dec.nextFrameAsync();
    dec.reset();
    check(await waiting.then(()=>false,e=>e.code===5),"stale wait");
    dec.configure(reader.config);
    const first=await reader.read();
    check(first.type==="key"&&first.duration>0,"first keyframe");
    await dec.decodeReady();
    dec.decode(first);
    await dec.flush();
    const frame=await dec.nextFrameAsync();
    check(frame&&frame.timestamp===first.timestamp&&frame.colorSpace.matrix!==undefined,"metadata");
    check(await dec.nextFrameAsync()===null,"eof");
    for(const format of ["rgba8unorm","r8unorm"]){
        const texture=device.createTexture({size:[frame.codedWidth,frame.codedHeight],format,usage:3});
        if(format==="r8unorm")await frame.copyPlaneToTexture(0,device.queue,{texture});
        else await frame.copyToTexture(device.queue,{texture});
        const stride=Math.ceil(frame.codedWidth*(format==="r8unorm"?1:4)/256)*256;
        const size=stride*frame.codedHeight,buffer=device.createBuffer({size,usage:9});
        const encoder=device.createCommandEncoder();
        encoder.copyTextureToBuffer({texture},{buffer,bytesPerRow:stride},[frame.codedWidth,frame.codedHeight]);
        device.queue.submit([encoder.finish()]);
        await buffer.mapAsync(1);
        const gpu=new Uint8Array(buffer.getMappedRange()),opts=format==="r8unorm"?{}:{format:"RGBA"};
        const cpu=new Uint8Array(frame.allocationSize(opts));
        await frame.copyTo(cpu,opts);
        const row=frame.layout(opts).layout[0].stride;
        for(let i=0;i<row*frame.codedHeight;i++)check(cpu[i]===gpu[Math.floor(i/row)*stride+i%row],"readback");
        buffer.unmap();buffer.destroy();texture.destroy();
    }
    frame.close();dec.close();
    check(await reader.seek(0)===first.timestamp,"seek");
    let count=0;
    for await(const chunk of reader)count++;
    check(count===reader.length,"read to EOF");
    reader.close();
    console.log("AV1 OK",name,count);
}
for(const name of ["main.js","broken0","broken1","broken2","broken3","untiled.ivf"]){
    if((await fetch(name)).ok)check(await AV1Reader.open(name).then(()=>false,()=>true),"accepted "+name);
}
console.log("JS reader OK");
Zeus.exit();
