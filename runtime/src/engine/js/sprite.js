// Texture queries are serviced by the player's manifest-checked transcoder.
async function assetBytes(path){
    const response=await fetch(path);
    if(!response.ok)throw failure(2,path);
    return new Uint8Array(await response.arrayBuffer());
}
zeus.texture={
    async info(path){
        const bytes=await assetBytes(path+"?info");
        if(bytes.byteLength!==24)throw failure(6,path);
        const [id,width,height,mipLevelCount,layers,faces]=new Uint32Array(bytes.buffer);
        const formats=abi.enums.texture_format;
        const name=Object.keys(formats).find(k=>formats[k]===id);
        if(!name)throw failure(6,path);
        const format=name.replace(/^(bc\d|etc2|eac|astc)(.+?)(unorm|snorm|ufloat|float)/,"$1-$2-$3")
            .replace(/srgb$/,"-srgb");
        return {format,width,height,mipLevelCount,layers,faces,blockSize:id>=formats.bc1rgbaunorm?4:1};
    },
    image(path,level=0,layer=0){return assetBytes(path+"?level="+level+"&layer="+layer);},
    async load(device,path,usage=6){
        const {format,width,height,mipLevelCount,layers,blockSize:b}=await this.info(path);
        const texture=device.createTexture({format,size:[width,height,layers],mipLevelCount,usage:usage|2});
        try{
            for(let level=0;level<mipLevelCount;level++)for(let layer=0;layer<layers;layer++){
                const data=await this.image(path,level,layer);
                const across=Math.ceil(Math.max(1,width>>level)/b),down=Math.ceil(Math.max(1,height>>level)/b);
                await device.queue.writeTextureAsync({texture,mipLevel:level,origin:[0,0,layer]},data,
                    {bytesPerRow:data.length/down,rowsPerImage:down},[across*b,down*b,1]);
            }
            return texture;
        }catch(e){texture.destroy();texture.release();throw e;}
    }
};
function place([a,b,c,d,tx,ty],x,y,w,h){return [a*w,b*w,c*h,d*h,a*x+c*y+tx,b*x+d*y+ty];}
function nineSlice(matrix,{x=0,y=0,width:w,height:h,frame=[0,0,1,1],pixelWidth:pw,pixelHeight:ph,
    left=0,top=0,right=0,bottom=0,tint=0xffffffff,flags=0}){
    if(!(w>0&&h>0&&pw>0&&ph>0))return [];
    const sx=Math.min(1,w/(left+right)),sy=Math.min(1,h/(top+bottom));
    const xs=[0,left*sx,w-right*sx,w],ys=[0,top*sy,h-bottom*sy,h];
    const us=[0,left/pw,1-right/pw,1],vs=[0,top/ph,1-bottom/ph,1];
    const result=[];
    for(let r=0;r<3;r++)for(let c=0;c<3;c++){
        const width=xs[c+1]-xs[c],height=ys[r+1]-ys[r];
        if(width>0&&height>0)result.push({
            matrix:place(matrix,x+xs[c],y+ys[r],width,height),tint,flags,
            u:frame[0]+us[c]*frame[2],v:frame[1]+vs[r]*frame[3],
            width:(us[c+1]-us[c])*frame[2],height:(vs[r+1]-vs[r])*frame[3]
        });
    }
    return result;
}
zeus.sprite={
    NEAREST:1,REPEAT:2,PREMULTIPLIED:4,NORMAL:0,ADD:16,MULTIPLY:32,SCREEN:48,
    prepare:(format="rgba8unorm",flags=0)=>!!gpu(0x100f,enumValue("texture_format",format),256|(flags&8)),
    place,nineSlice
};
