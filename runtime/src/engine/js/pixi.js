// The same logical 1280x720 vector surface and sprite batches as pixi.hpp.
// All assets are local to this rank. No generated shader source is accepted.
export class Point {
    constructor(x=0,y=x){this.set(x,y);}
    set(x=0,y=x){this.x=x;this.y=y;return this;}
    copyFrom(p){return this.set(p.x,p.y);}
    copyTo(p){return Object.assign(p,{x:this.x,y:this.y});}
    equals(p){return p.x===this.x&&p.y===this.y;}
    clone(){return new Point(this.x,this.y);}
}
function point(p,fallback=0){return typeof p==="object"&&p?new Point(p.x,p.y):new Point(p??fallback);}
export class Rectangle {
    constructor(x=0,y=0,width=0,height=0){Object.assign(this,{x,y,width,height});}
    get left(){return this.x;}
    get right(){return this.x+this.width;}
    get top(){return this.y;}
    get bottom(){return this.y+this.height;}
    contains(x,y){return x>=this.x&&x<this.right&&y>=this.y&&y<this.bottom;}
}
export class Matrix {
    constructor(a=1,b=0,c=0,d=1,tx=0,ty=0){Object.assign(this,{a,b,c,d,tx,ty});}
    apply({x,y}){return new Point(this.a*x+this.c*y+this.tx,this.b*x+this.d*y+this.ty);}
    applyInverse({x,y}){
        const {a,b,c,d,tx,ty}=this,k=1/(a*d-b*c);
        return new Point((d*(x-tx)-c*(y-ty))*k,(a*(y-ty)-b*(x-tx))*k);
    }
    append(m){
        const {a,b,c,d}=this,{x,y}=this.apply({x:m.tx,y:m.ty});
        this.a=a*m.a+c*m.b;this.b=b*m.a+d*m.b;
        this.c=a*m.c+c*m.d;this.d=b*m.c+d*m.d;
        this.tx=x;this.ty=y;return this;
    }
    translate(x,y){this.tx+=x;this.ty+=y;return this;}
    scale(x,y=x){this.a*=x;this.c*=x;this.tx*=x;this.b*=y;this.d*=y;this.ty*=y;return this;}
    rotate(t){const c=Math.cos(t),s=Math.sin(t);return Object.assign(this,new Matrix(c,s,-s,c).append(this));}
    identity(){return Object.assign(this,new Matrix());}
    clone(){return new Matrix(...this.array());}
    array(){return [this.a,this.b,this.c,this.d,this.tx,this.ty];}
}
function color(value=0xffffff){
    if(typeof value==="string"){
        let hex=value.replace(/^#/,"");
        if(hex.length===3)hex=hex.replace(/./g,"$&$&");
        return parseInt(hex,16)&0xffffff;
    }
    return Number(value)&0xffffff;
}
function rgba(value,alpha=1){return ((color(value)<<8)|Math.round(Math.min(1,Math.max(0,alpha))*255))>>>0;}
function multiply(a,b){
    b=color(b);
    if(b===0xffffff)return a;
    const channel=i=>Math.round(((a>>i)&255)*((b>>i)&255)/255)<<i;
    return channel(16)|channel(8)|channel(0);
}
export const UPDATE_PRIORITY=Object.freeze({INTERACTION:50,HIGH:25,NORMAL:0,LOW:-25,UTILITY:-50});
export class Ticker {
    static shared=new Ticker(true);
    constructor(autoStart=false){
        Object.assign(this,{autoStart,speed:1,started:false,lastTime:-1,deltaTime:1,deltaMS:1000/60,
            elapsedMS:1000/60,FPS:60,minFPS:10,maxFPS:0});
        this.listeners=[];
        this.tick=ms=>{this.request=0;this.update(ms);this.schedule();};
    }
    schedule(){if(!this.request&&this.started&&this.listeners.length)this.request=requestAnimationFrame(this.tick);}
    add(fn,context=null,priority=0,once=false){
        this.listeners.push({fn,context,priority,once});
        this.listeners.sort((a,b)=>b.priority-a.priority);
        if(this.autoStart)this.start();else this.schedule();
        return this;
    }
    addOnce(fn,context,priority){return this.add(fn,context,priority,true);}
    remove(fn,context){
        this.listeners=this.listeners.filter(l=>!(l.fn===fn&&(context===undefined||context===l.context)||l.context===fn));
        return this;
    }
    start(){if(!this.started)this.lastTime=-1;this.started=true;this.schedule();}
    stop(){this.started=false;if(this.request)cancelAnimationFrame(this.request);this.request=0;}
    destroy(){this.stop();this.listeners.length=0;}
    update(now=performance.now()){
        if(this.lastTime<0)this.lastTime=this.lastFrame=now;
        const elapsed=now-this.lastTime;
        if(this.maxFPS>0){
            const ms=1000/this.maxFPS,since=now-this.lastFrame;
            if(since+0.5<ms)return;
            this.lastFrame=now-since%ms;
        }
        if(elapsed>0)this.FPS=1000/elapsed;
        this.elapsedMS=this.minFPS>0?Math.min(elapsed,1000/this.minFPS):elapsed;
        this.deltaMS=this.elapsedMS*this.speed;this.deltaTime=this.deltaMS*.06;this.lastTime=now;
        for(const l of this.listeners.slice()){
            const i=this.listeners.indexOf(l);
            if(i<0)continue;
            if(l.once)this.listeners.splice(i,1);
            l.fn.call(l.context,this);
        }
    }
}
let device,opening;
const cache=new Map(),aliases=new Map(),loading=new Map(),faces=new Map();
function gpuDevice(){
    return opening??=(async()=>{
        const a=await navigator.gpu.requestAdapter();
        const requiredFeatures=[...a.features].filter(x=>x.startsWith("texture-compression-"));
        device=await a.requestDevice({requiredFeatures});
        const gpu=device.createTexture({format:"rgba8unorm",size:[1,1],usage:6});
        device.queue.writeTexture({texture:gpu},new Uint8Array([255,255,255,255]),{bytesPerRow:4},[1,1]);
        Texture.WHITE=new Texture(new TextureSource(gpu));
        return device;
    })();
}
export class TextureSource {
    constructor(gpu,{scaleMode="linear",addressMode="clamp-to-edge",premultiplied=false}={}){
        Object.assign(this,{gpu,width:gpu.width,height:gpu.height,scaleMode,addressMode,premultiplied});
    }
    destroy(){this.gpu?.destroy();this.gpu?.release();this.gpu=null;}
    flags(blend){
        return (this.scaleMode==="nearest"?1:0)|(this.addressMode==="repeat"?2:0)|
            (this.premultiplied?4:0)|({normal:0,add:16,multiply:32,screen:48}[blend]??0);
    }
}
export class Texture {
    constructor(options={}){
        if(options instanceof TextureSource)options={source:options};
        const {source,frame=new Rectangle(0,0,source?.width,source?.height),trim,rotate=0}=options;
        const orig=options.orig??(rotate?new Rectangle(0,0,frame.height,frame.width):new Rectangle(0,0,frame.width,frame.height));
        Object.assign(this,{source,frame,orig,trim,rotate,trimmed:!!trim,defaultAnchor:point(options.defaultAnchor),
            width:orig.width,height:orig.height});
    }
    static EMPTY=new Texture();
    static from(id){return id instanceof Texture?id:Assets.get(id)??Texture.EMPTY;}
    destroy(destroySource=false){if(destroySource)this.source?.destroy();this.source=null;}
    uv(){
        const {frame:f,source:s}=this;
        return [f.x/s.width,f.y/s.height,f.width/s.width,f.height/s.height];
    }
}
export class RenderTexture extends Texture {
    static create({width=100,height=100}={}){
        if(!device)throw Error("RenderTexture.create before initialization");
        const gpu=device.createTexture({format:"rgba8unorm",size:[Math.max(1,width),Math.max(1,height)],usage:21});
        return new RenderTexture(new TextureSource(gpu,{premultiplied:true}));
    }
}
export class Spritesheet {
    constructor(texture,data){
        this.texture=texture;this.data=typeof data==="string"?JSON.parse(data):data;
        this.textures=Object.create(null);this.animations=Object.create(null);
    }
    async parse(){
        const {frames,animations,meta}=this.data,k=1/Number(meta?.scale||1);
        if(!frames||!(k>0&&isFinite(k)))throw TypeError("Invalid spritesheet");
        const names=[];
        for(const [name,f] of Object.entries(frames)){
            const id=f.filename??name,{x,y,w,h}=f.frame,s=f.sourceSize??f.frame,t=f.spriteSourceSize;
            if(!(w>0&&h>0&&s.w>0&&s.h>0))throw TypeError("Invalid sprite "+id);
            const texture=new Texture({source:this.texture.source,defaultAnchor:f.anchor,
                frame:new Rectangle(x,y,f.rotated?h:w,f.rotated?w:h),rotate:f.rotated?2:0,
                orig:new Rectangle(0,0,k*s.w,k*s.h),trim:f.trimmed?new Rectangle(t.x*k,t.y*k,w*k,h*k):null});
            names.push(id);this.textures[id]=texture;
        }
        for(const [name,ids] of Object.entries(animations??{})){
            this.animations[name]=ids.map(id=>{
                const t=this.textures[typeof id==="number"?names[id]:id];
                if(!t)throw TypeError("Unknown animation frame "+id);
                return t;
            });
        }
        for(const id of names)cache.set(id,this.textures[id]);
        return this.textures;
    }
}
export class BitmapFont {
    constructor(text){
        this.chars=new Map();this.kernings=new Map();this.pages=[];this.files=[];
        for(const match of text.matchAll(/(?:^|<)\s*(info|common|page|char|kerning)\s+([^>\r\n]*)/gm)){
            const fields=Object.create(null);
            for(const [,key,a,b,c] of match[2].matchAll(/(\w+)=(?:"([^"]*)"|'([^']*)'|([^\s/>]+))/g)){
                const value=a??b??c;
                fields[key]=key==="file"||key==="face"?value:Number(value);
            }
            const f=fields;
            switch(match[1]){
                case "info":this.fontFamily=f.face;this.size=Math.abs(f.size);break;
                case "common":this.lineHeight=f.lineHeight;this.base=f.base;this.scaleW=f.scaleW;this.scaleH=f.scaleH;break;
                case "page":
                    if(!Number.isInteger(f.id)||f.id<0||f.id>255)throw TypeError("Invalid font page");
                    this.files[f.id]=f.file;break;
                case "char":this.chars.set(f.id,f);break;
                case "kerning":this.kernings.set(f.first*0x110000+f.second,f.amount);break;
            }
        }
        if(!(this.fontFamily&&this.size>0&&this.lineHeight>0&&this.files.length&&this.chars.size))
            throw TypeError("Invalid bitmap font");
        for(const g of this.chars.values())if(!this.files[g.page])throw TypeError("Unknown font page");
    }
    layout(text,{fontSize,letterSpacing=0,wordWrap=false,wordWrapWidth=100,align="left"}={}){
        const k=(fontSize||this.size)/this.size,lineHeight=k*this.lineHeight;
        const glyphs=[],lines=[{start:0,width:0}];
        let pen=0,prev=0,space;
        for(const ch of String(text)){
            if(ch==="\n"){lines.push({start:glyphs.length,width:0});pen=prev=0;space=null;continue;}
            const id=ch.codePointAt(0),g=this.chars.get(id);
            if(!g||ch==="\r")continue;
            pen+=k*(this.kernings.get(prev*0x110000+id)??0);
            const line=lines.at(-1),advance=k*g.xadvance+letterSpacing;
            if(ch===" ")space={at:glyphs.length,pen:pen+advance,width:line.width};
            if(g.width>0&&g.height>0){
                glyphs.push({x:pen+k*g.xoffset,y:(lines.length-1)*lineHeight+k*g.yoffset,w:g.width*k,h:g.height*k,
                    u:g.x,v:g.y,uw:g.width,vh:g.height,page:g.page});
                line.width=pen+k*(g.xoffset+g.width);
            }
            pen+=advance;prev=id;
            if(wordWrap&&wordWrapWidth>0&&line.width>wordWrapWidth&&space){
                line.width=space.width;
                const next={start:space.at,width:0};lines.push(next);
                for(let i=next.start;i<glyphs.length;i++){
                    const g=glyphs[i];g.x-=space.pen;g.y+=lineHeight;next.width=g.x+g.w;
                }
                pen-=space.pen;space=null;
            }
        }
        const width=lines.reduce((n,l)=>Math.max(n,l.width),0),factor=align==="right"?1:align==="center"?.5:0;
        if(factor)lines.forEach((l,i)=>{
            const end=lines[i+1]?.start??glyphs.length;
            for(let j=l.start;j<end;j++)glyphs[j].x+=(width-l.width)*factor;
        });
        return {glyphs,width,height:lineHeight*lines.length};
    }
}
function imagePath(path,image){
    return path.slice(0,path.lastIndexOf("/")+1)+image.replace(/\.[^./]+$/,".ktx2");
}
async function asset(path){
    if(path.endsWith(".ktx2"))return new Texture(new TextureSource(await Zeus.texture.load(await gpuDevice(),path)));
    const res=await fetch(path);
    if(!res.ok)throw Error("Missing asset "+path);
    if(path.endsWith(".json")){
        const data=await res.json(),sheet=new Spritesheet(await Assets.load(imagePath(path,data.meta.image)),data);
        await sheet.parse();return sheet;
    }
    if(/\.(fnt|xml)$/.test(path)){
        const font=new BitmapFont(await res.text());
        font.pages=await Promise.all(font.files.map(name=>Assets.load(imagePath(path,name))));
        faces.set(font.fontFamily,font);return font;
    }
    throw Error("Unknown asset type "+path);
}
export const Assets={
    add({alias,src}){aliases.set(alias,src);},
    get(id){return cache.get(aliases.get(id)??id)??faces.get(id);},
    async load(id){
        if(Array.isArray(id))return Object.fromEntries(await Promise.all(id.map(async k=>[k,await Assets.load(k)])));
        const path=aliases.get(id)??id;
        if(cache.has(path))return cache.get(path);
        if(!loading.has(path))loading.set(path,asset(path).then(item=>{cache.set(path,item);return item;}).finally(()=>loading.delete(path)));
        return loading.get(path);
    },
    async unload(id){
        const path=aliases.get(id)??id;
        if(loading.has(path))await loading.get(path);
        const item=cache.get(path);
        if(item instanceof Spritesheet)for(const [k,t] of Object.entries(item.textures))if(cache.get(k)===t)cache.delete(k);
        if(item instanceof BitmapFont&&faces.get(item.fontFamily)===item)faces.delete(item.fontFamily);
        cache.delete(path);
    }
};

class Bounds {
    minX=Infinity;minY=Infinity;maxX=-Infinity;maxY=-Infinity;
    add(x,y){
        this.minX=Math.min(x,this.minX);this.minY=Math.min(y,this.minY);
        this.maxX=Math.max(x,this.maxX);this.maxY=Math.max(y,this.maxY);
    }
    rectangle(){
        if(this.minX>this.maxX)return new Rectangle();
        return new Rectangle(this.minX,this.minY,this.maxX-this.minX,this.maxY-this.minY);
    }
}
export class Container {
    constructor(o={}){
        this.position=point(o.position);this.scale=point(o.scale,1);this.pivot=point(o.pivot);this.skew=point(o.skew);
        if(o.x!=null)this.x=o.x;
        if(o.y!=null)this.y=o.y;
        this.rotation=o.rotation??0;
        if(o.angle!=null)this.angle=o.angle;
        this.alpha=o.alpha??1;this.tint=o.tint??0xffffff;this.blendMode=o.blendMode??"inherit";
        this.visible=o.visible??true;this.renderable=o.renderable??true;this.label=o.label??"";
        this.zIndex=o.zIndex??0;this.sortableChildren=!!o.sortableChildren;
        this.children=[];this.parent=null;this.worldAlpha=1;this.destroyed=false;
        this.worldTransform=new Matrix();this.localTransform=new Matrix();
        if(o.children)this.addChild(...o.children);
    }
    get x(){return this.position.x;}set x(v){this.position.x=v;}
    get y(){return this.position.y;}set y(v){this.position.y=v;}
    get angle(){return this.rotation*180/Math.PI;}set angle(v){this.rotation=v*Math.PI/180;}
    dimensions(){return this.getLocalBounds();}
    get width(){return Math.abs(this.scale.x)*this.dimensions().width;}
    get height(){return Math.abs(this.scale.y)*this.dimensions().height;}
    set width(v){const w=this.dimensions().width;if(w)this.scale.x=(this.scale.x<0?-v:v)/w;}
    set height(v){const h=this.dimensions().height;if(h)this.scale.y=(this.scale.y<0?-v:v)/h;}
    getSize(){return {width:this.width,height:this.height};}
    setSize(w,h=w){this.width=w;this.height=h;}
    addChild(...children){for(const c of children)this.addChildAt(c,this.children.length);return children[0];}
    addChildAt(child,index){
        for(let p=this;p;p=p.parent)if(child===p)throw RangeError("Scene graph cycle");
        child.removeFromParent();child.parent=this;this.children.splice(index,0,child);return child;
    }
    removeChild(...children){
        for(const child of children){
            const i=this.getChildIndex(child);
            if(i>=0){this.children.splice(i,1);child.parent=null;}
        }
        return children[0];
    }
    removeChildAt(index){return this.removeChild(this.getChildAt(index));}
    removeChildren(start=0,end=this.children.length){
        const found=this.children.splice(start,end-start);
        for(const c of found)c.parent=null;
        return found;
    }
    removeFromParent(){this.parent?.removeChild(this);}
    getChildAt(index){return this.children[index]??null;}
    getChildIndex(c){return this.children.indexOf(c);}
    setChildIndex(c,i){if(c.parent===this)this.addChildAt(c,i);}
    getChildByLabel(name,deep=false){
        for(const child of this.children){
            if(child.label===name)return child;
            if(deep){const found=child.getChildByLabel(name,true);if(found)return found;}
        }
        return null;
    }
    destroy(options={}){
        this.removeFromParent();
        for(const c of this.removeChildren())if(options===true||options.children)c.destroy(options);
        this.destroyed=true;
    }
    updateLocalTransform(){
        const m=this.localTransform,{scale,skew,rotation,pivot}=this;
        m.a=Math.cos(rotation+skew.y)*scale.x;m.b=Math.sin(rotation+skew.y)*scale.x;
        m.c=-Math.sin(rotation-skew.x)*scale.y;m.d=Math.cos(rotation-skew.x)*scale.y;
        m.tx=this.x-pivot.x*m.a-pivot.y*m.c;m.ty=this.y-pivot.x*m.b-pivot.y*m.d;
        return m;
    }
    world(){return (this.parent?.world()??new Matrix()).append(this.updateLocalTransform());}
    getGlobalPosition(){return this.parent?this.parent.toGlobal(this.position):this.position.clone();}
    toGlobal(p){return this.world().apply(p);}
    toLocal(p,from){return this.world().applyInverse(from?from.toGlobal(p):p);}
    content(){return new Rectangle();}
    bounds(m,b){
        const rect=this.content();
        if(rect.width>0&&rect.height>0){
            for(const x of [rect.x,rect.x+rect.width])for(const y of [rect.y,rect.y+rect.height]){
                const p=m.apply({x,y});b.add(p.x,p.y);
            }
        }
        for(const child of this.children)if(child.visible)child.bounds(m.clone().append(child.updateLocalTransform()),b);
        return b;
    }
    getLocalBounds(){return this.bounds(new Matrix(),new Bounds()).rectangle();}
    getBounds(){return this.bounds(this.world(),new Bounds()).rectangle();}
    draw(){}
    render(renderer,parent=new Matrix(),alpha=1,tint=0xffffff,blend="normal"){
        if(!this.visible||this.destroyed)return;
        this.worldTransform=parent.clone().append(this.updateLocalTransform());
        this.worldAlpha=alpha*this.alpha;
        if(!(this.worldAlpha>0))return;
        tint=multiply(tint,this.tint);
        if(this.blendMode!=="inherit")blend=this.blendMode;
        if(this.renderable)this.draw(renderer,rgba(tint,this.worldAlpha),blend);
        if(this.sortableChildren)this.children.sort((a,b)=>a.zIndex-b.zIndex);
        for(const child of this.children)child.render(renderer,this.worldTransform,this.worldAlpha,tint,blend);
    }
}
function anchored(anchor,w,h){return new Rectangle(-anchor.x*w,-anchor.y*h,w,h);}
function sprite(r,m,t,ax,ay,tint,blend){
    if(!t?.source?.gpu)return;
    const part=t.trim??t.orig,{width:w,height:h}=part;
    const left=part.x-ax*t.width,top=part.y-ay*t.height;
    const placed=t.rotate?m.clone().append(new Matrix(0,-h,w,0,left,top+h)).array():
        Zeus.sprite.place(m.array(),left,top,w,h);
    const [u,v,width,height]=t.uv();
    r.sprite(t.source,{matrix:placed,u,v,width,height,tint,flags:t.source.flags(blend)});
}
export class Sprite extends Container {
    constructor(options={}){
        const o=options instanceof Texture?{texture:options}:options;
        super(o);this.texture=o.texture??Texture.EMPTY;this.anchor=point(o.anchor??this.texture.defaultAnchor);
        if(o.width!=null)this.width=o.width;
        if(o.height!=null)this.height=o.height;
    }
    static from(t){return new Sprite(Texture.from(t));}
    dimensions(){return this.texture.orig;}
    content(){return anchored(this.anchor,this.texture.width,this.texture.height);}
    draw(r,tint,blend){sprite(r,this.worldTransform,this.texture,this.anchor.x,this.anchor.y,tint,blend);}
}
export class AnimatedSprite extends Sprite {
    constructor(options){
        const o=Array.isArray(options)?{textures:options}:options;
        super({...o,texture:o.textures[0]});
        this.textures=o.textures;this.animationSpeed=o.animationSpeed??1;this.loop=o.loop??true;
        this.playing=false;this.currentFrame=this.time=0;
        this.onComplete=o.onComplete;this.onLoop=o.onLoop;this.onFrameChange=o.onFrameChange;
    }
    get totalFrames(){return this.textures.length;}
    play(){if(!this.playing&&this.totalFrames){this.playing=true;Ticker.shared.add(this.update,this,UPDATE_PRIORITY.HIGH);}}
    stop(){this.playing=false;Ticker.shared.remove(this.update,this);}
    destroy(options){this.stop();super.destroy(options);}
    gotoAndStop(frame){this.stop();this.show(frame);}
    gotoAndPlay(frame){this.show(frame);this.play();}
    show(t){
        this.time=Math.max(0,Math.min(t,this.totalFrames-Number.EPSILON*this.totalFrames));
        const frame=Math.floor(this.time);
        if(frame!==this.currentFrame){this.currentFrame=frame;this.texture=this.textures[frame];this.onFrameChange?.(frame);}
    }
    update(t){
        const n=this.totalFrames;
        if(!n)return;
        let next=this.time+this.animationSpeed*t.deltaTime;
        if(next<0||next>=n){
            if(!this.loop){this.gotoAndStop(next<0?0:n-1);this.onComplete?.();return;}
            next=(next%n+n)%n;this.onLoop?.();
        }
        this.show(next);
    }
}
class SizedSprite extends Container {
    constructor(o){
        super(o);this.texture=o.texture??Texture.EMPTY;this.anchor=point(o.anchor);
        this.width=o.width??256;this.height=o.height??256;
    }
    get width(){return this.w;}set width(v){this.w=v;}
    get height(){return this.h;}set height(v){this.h=v;}
    content(){return anchored(this.anchor,this.w,this.h);}
}
export class TilingSprite extends SizedSprite {
    constructor(o){super(o);this.tilePosition=point(o.tilePosition);this.tileScale=point(o.tileScale,1);}
    draw(r,tint,blend){
        const s=this.texture.source;
        if(!s?.gpu||!(this.w>0&&this.h>0))return;
        const tw=s.width*this.tileScale.x,th=s.height*this.tileScale.y,{x,y}=this.content();
        r.sprite(s,{matrix:Zeus.sprite.place(this.worldTransform.array(),x,y,this.w,this.h),
            u:-this.tilePosition.x/tw,v:-this.tilePosition.y/th,width:this.w/tw,height:this.h/th,tint,flags:s.flags(blend)|2});
    }
}
export class NineSliceSprite extends SizedSprite {
    constructor(o){
        super({width:o.texture?.width,height:o.texture?.height,...o});
        for(const k of ["leftWidth","rightWidth","topHeight","bottomHeight"])this[k]=o[k]??10;
    }
    draw(r,tint,blend){
        const t=this.texture,s=t.source;
        if(!s?.gpu)return;
        const cells=Zeus.sprite.nineSlice(this.worldTransform.array(),{...this.content(),frame:t.uv(),
            pixelWidth:t.width,pixelHeight:t.height,left:this.leftWidth,right:this.rightWidth,
            top:this.topHeight,bottom:this.bottomHeight,tint,flags:s.flags(blend)});
        for(const cell of cells)r.sprite(s,cell);
    }
}
export class Particle {
    constructor(o){
        Object.assign(this,{x:0,y:0,scaleX:1,scaleY:1,anchorX:0,anchorY:0,rotation:0,alpha:1,tint:0xffffff},
            o instanceof Texture?{texture:o}:o);
    }
}
export class ParticleContainer extends Container {
    constructor(o={}){super(o);this.particleChildren=[];}
    addParticle(p){this.particleChildren.push(p);return p;}
    removeParticle(p){const i=this.particleChildren.indexOf(p);if(i>=0)this.particleChildren.splice(i,1);return p;}
    removeParticles(){this.particleChildren.length=0;}
    draw(r,tint,blend){
        for(const p of this.particleChildren){
            const c=Math.cos(p.rotation),s=Math.sin(p.rotation);
            const m=this.worldTransform.clone().append(new Matrix(c*p.scaleX,s*p.scaleX,-s*p.scaleY,c*p.scaleY,p.x,p.y));
            sprite(r,m,p.texture,p.anchorX,p.anchorY,rgba(multiply(tint>>>8,p.tint),(tint&255)*p.alpha/255),blend);
        }
    }
}
export class BitmapText extends Container {
    constructor(o){super(o);this.text=o.text??"";this.style=o.style??{};this.anchor=point(o.anchor);}
    layout(){
        const f=faces.get(this.style.fontFamily)??Assets.get(this.style.fontFamily);
        if(!f)return {glyphs:[],width:0,height:0};
        const key=JSON.stringify([this.text,this.style]);
        if(key!==this.key||f!==this.font){this.key=key;this.font=f;this.laid=f.layout(this.text,this.style);}
        return this.laid;
    }
    content(){const {width,height}=this.layout();return anchored(this.anchor,width,height);}
    draw(r,tint,blend){
        const {glyphs}=this.layout(),{x,y}=this.content();
        tint=(multiply(tint>>>8,this.style.fill)<<8)|(tint&255);
        for(const g of glyphs){
            const s=this.font.pages[g.page].source;
            if(s?.gpu)r.sprite(s,{matrix:Zeus.sprite.place(this.worldTransform.array(),x+g.x,y+g.y,g.w,g.h),
                u:g.u/s.width,v:g.v/s.height,width:g.uw/s.width,height:g.vh/s.height,tint,flags:s.flags(blend)});
        }
    }
}

const scenes=new FinalizationRegistry(id=>Zeus.vector.release(id));
export class Graphics extends Container {
    constructor(options){super(options);this.clear();}
    clear(){
        if(this.sceneId){scenes.unregister(this);Zeus.vector.release(this.sceneId);}
        this.sceneId=0;this.dirty=false;this.svg="";this.box=new Bounds();
        this.path="";this.points=new Bounds();this.painted=false;return this;
    }
    destroy(options){this.clear();super.destroy(options);}
    command(op,...args){
        if(this.painted){this.path="";this.painted=false;this.points=new Bounds();}
        if(!args.every(Number.isFinite))throw TypeError("Invalid path coordinates");
        this.path+=op+args.join(" ");
        for(let i=op==="A"?5:0;i<args.length;i+=2)this.points.add(args[i],args[i+1]);
        return this;
    }
    moveTo(x,y){return this.command("M",x,y);}
    lineTo(x,y){return this.command(this.path&&!this.painted?"L":"M",x,y);}
    quadraticCurveTo(a,b,x,y){
        if(this.painted||!this.path)this.moveTo(a,b);
        return this.command("Q",a,b,x,y);
    }
    bezierCurveTo(a,b,c,d,x,y){
        if(this.painted||!this.path)this.moveTo(a,b);
        return this.command("C",a,b,c,d,x,y);
    }
    closePath(){if(this.path&&!this.painted)this.command("Z");return this;}
    rect(x,y,w,h){return this.moveTo(x,y).lineTo(x+w,y).lineTo(x+w,y+h).lineTo(x,y+h).closePath();}
    roundRect(x,y,w,h,r=20){
        r=Math.min(r,w/2,h/2);
        if(r<=0)return this.rect(x,y,w,h);
        return this.moveTo(x+r,y).lineTo(x+w-r,y).command("A",r,r,0,0,1,x+w,y+r)
            .lineTo(x+w,y+h-r).command("A",r,r,0,0,1,x+w-r,y+h)
            .lineTo(x+r,y+h).command("A",r,r,0,0,1,x,y+h-r)
            .lineTo(x,y+r).command("A",r,r,0,0,1,x+r,y).closePath();
    }
    ellipse(x,y,rx,ry){
        this.moveTo(x+rx,y).command("A",rx,ry,0,1,1,x-rx,y).command("A",rx,ry,0,1,1,x+rx,y).closePath();
        this.points.add(x,y-ry);this.points.add(x,y+ry);return this;
    }
    circle(x,y,r){return this.ellipse(x,y,r,r);}
    arc(x,y,r,from,to,ccw=false){
        const turn=2*Math.PI;
        let sweep=to-from;
        if(ccw&&sweep>0||!ccw&&sweep<0)sweep=sweep%turn+(ccw?-turn:turn);
        sweep=Math.max(-turn,Math.min(turn,sweep));
        this.lineTo(x+r*Math.cos(from),y+r*Math.sin(from));
        const n=Math.ceil(Math.abs(sweep)*2/Math.PI);
        for(let i=1;i<=n;i++){
            const t=from+sweep*i/n;
            this.command("A",r,r,0,0,+(sweep>0),x+r*Math.cos(t),y+r*Math.sin(t));
        }
        this.points.add(x-r,y-r);this.points.add(x+r,y+r);return this;
    }
    poly(points,close=true){
        const p=typeof points[0]==="number"?points:points.flatMap(q=>[q.x??q[0],q.y??q[1]]);
        for(let i=0;i<p.length;i+=2)this.command(i?"L":"M",p[i],p[i+1]);
        return close?this.closePath():this;
    }
    fill(style){return this.paint(style,0);}
    stroke(style={}){return this.paint(style,style.width??1);}
    paint(style={},width){
        if(!this.path)return this;
        const hex=color(typeof style==="object"?style.color:style).toString(16).padStart(6,"0");
        const alpha=Math.round(Math.min(1,Math.max(0,style.alpha??1))*255)/255;
        const attr=width?'fill="none" stroke-width="'+Number(width)+'" stroke':"fill";
        this.svg+='<path d="'+this.path+'" '+attr+'="#'+hex+'" '+(width?"stroke":"fill")+'-opacity="'+alpha+'"/>';
        const p=this.points;
        this.box.add(p.minX-width/2,p.minY-width/2);this.box.add(p.maxX+width/2,p.maxY+width/2);
        this.dirty=this.painted=true;return this;
    }
    content(){return this.box.rectangle();}
    scene(){
        if(this.dirty){
            const svg='<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="720">'+this.svg+'</svg>';
            const id=Zeus.vector.fromSVG(svg,this.sceneId);
            scenes.unregister(this);scenes.register(this,id,this);
            this.sceneId=id;this.dirty=false;
        }
        return this.sceneId;
    }
    draw(r,tint){const id=this.scene();if(id)r.drawing(id,this.worldTransform,tint);}
}
export class Renderer {
    constructor(){
        this.background={color:0,alpha:1};this.screen=new Rectangle();this.antialias=false;
        this.canvas=Zeus.canvas;this.surface=this.canvas.getContext("webgpu");
    }
    get width(){return this.screen.width;}
    get height(){return this.screen.height;}
    async resize(width,height){
        if(width<=0||height<=0||this.surface.pending)return;
        this.canvas.width=width;this.canvas.height=height;
        this.device=await gpuDevice();
        await this.surface.configureAsync({device,format:"rgba8unorm"});
        this.screen.width=width;this.screen.height=height;
    }
    room(n){
        if(this.batch.room>=n)return;
        this.batch.encode(this.encoder,this.target);
        this.batch=Zeus.vector.begin(0,{flags:this.flags|2});
    }
    sprite(source,item){
        this.room(15);
        const m=item.matrix;
        for(let i=0;i<6;i++)m[i]*=i%2?this.sy:this.sx;
        this.batch.sprite(source.gpu,item);
    }
    drawing(id,m,tint){
        this.room(10);
        this.batch.transform(id,m.clone().scale(this.sx,this.sy).array(),tint);
    }
    render(options){
        const {container,target,clear=true}=options instanceof Container?{container:options}:options;
        const picture=target?.source;
        this.target=target?picture.gpu:this.surface.getCurrentTexture();
        this.sx=1280/(picture?.width??this.width);this.sy=720/(picture?.height??this.height);
        this.flags=(this.antialias?0:8)|(target&&!clear?2:0);
        this.encoder=device.createCommandEncoder();
        const bg=target?0:rgba(this.background.color,this.background.alpha);
        this.batch=Zeus.vector.begin(bg,{flags:this.flags});
        try{
            container?.render(this);
            this.batch.encode(this.encoder,this.target);
            device.queue.submit([this.encoder.finish()]);
        }finally{
            this.encoder.release();this.batch=this.encoder=this.target=null;
        }
    }
}
export class Application {
    constructor(){
        this.stage=new Container();this.renderer=new Renderer();this.ticker=new Ticker();
        this.screen=this.renderer.screen;this.canvas=this.renderer.canvas;
        this.resize=()=>this.renderer.resize(innerWidth,innerHeight);
    }
    async init({width,height,background=0,backgroundAlpha=1,antialias=false,autoStart=true}={}){
        const follow=!(width>0&&height>0);
        this.renderer.background={color:background,alpha:backgroundAlpha};this.renderer.antialias=antialias;
        await this.renderer.resize(follow?innerWidth:width,follow?innerHeight:height);
        if(!Zeus.sprite.prepare("rgba8unorm",antialias?0:8))throw Error("Sprite pipelines unavailable");
        if(follow)addEventListener("resize",this.resize);
        this.ticker.add(this.render,this,UPDATE_PRIORITY.LOW);
        if(autoStart)this.start();
    }
    start(){this.ticker.start();}
    stop(){this.ticker.stop();}
    render(){this.renderer.render(this.stage);}
    destroy(options={}){
        removeEventListener("resize",this.resize);this.ticker.destroy();this.stage.destroy(options);
        this.renderer.surface.unconfigure();
    }
}
