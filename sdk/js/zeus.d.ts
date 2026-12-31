/** Cartridge globals in addition to the supported web APIs. See sdk/README.md. */
type ZeusTransform = [number, number, number, number, number, number];
type ZeusVector = number;
type ZeusBytes = ArrayBuffer | ArrayBufferView;
type ZeusInput = ZeusBytes | ZeusBuffer;
type ZeusFormat = "gzip" | "deflate" | "deflate-raw" | "zstd";
interface ZeusWait { signal?:AbortSignal }
interface ZeusBuffer {
    readonly byteLength:number;
    read(offset?:number, count?:number):Uint8Array;
    retain():ZeusBuffer;
    release():void;
}
interface ZeusBufferBuilder {
    append(data:ZeusBytes):this;
    finish():ZeusBuffer;
    discard():void;
}
interface ZeusInputReader {
    read():ZeusInputTick|null;
    wait(options?:ZeusWait):Promise<ZeusInputTick|null>;
}
interface ZeusStyle {
    flags?:number; seed?:number; width?:number; intensity?:number;
    persistence?:number; bloom?:number; jitter?:number; falloff?:number;
}
interface ZeusSprite {
    matrix:ZeusTransform; u?:number; v?:number; width?:number; height?:number; tint?:number; flags?:number;
}
interface ZeusBatch {
    readonly room:number;
    part(scene:ZeusVector, id:number, matrix:ZeusTransform, tint?:number):this;
    polyline(points:number[][], width:number, color:number):this;
    polygon(points:number[][], color:number):this;
    circle(x:number, y:number, radius:number, width:number, color:number):this;
    bezier(x:number, y:number, a:number, b:number, c:number, d:number, u:number, v:number, width:number, color:number):this;
    sprites(texture:GPUTexture, items:ZeusSprite[], flags?:number):this;
    line(x:number, y:number, x2:number, y2:number, width:number, color:number):this;
    draw(scene:ZeusVector, x:number, y:number, angle?:number, scale?:number, tint?:number):this;
    transform(scene:ZeusVector, matrix:ZeusTransform, tint?:number, part?:number):this;
    sprite(texture:GPUTexture, options:{matrix:ZeusTransform, u?:number, v?:number,
        width?:number, height?:number, tint?:number, flags?:number}):this;
    moveTo(x:number, y:number):this;
    lineTo(x:number, y:number):this;
    quadraticCurveTo(x:number, y:number, u:number, v:number):this;
    bezierCurveTo(a:number, b:number, c:number, d:number, x:number, y:number):this;
    closePath():this;
    stroke(width:number, color:number):this;
    fill(color:number, evenOdd?:boolean):this;
    encode(encoder:GPUCommandEncoder, target:GPUTexture):void;
}
interface ZeusTransfer { readonly id:number }
interface ZeusStatus { peer:number; port:number; size:number }
type ZeusResult = Uint8Array | ZeusStatus;
type ZeusReceive = number | ArrayBufferView;
interface ZeusMPI {
    readonly rank:number;
    readonly size:number;
    setFrameRank(rank:number):number;
    trySend(peer:number, tag:number, data:ArrayBufferView):boolean;
    tryRecv(peer:number, tag:number, into?:ZeusReceive):Uint8Array|null;
    probe(peer:number, tag:number):ZeusStatus|null;
    send(peer:number, tag:number, data:ArrayBufferView):Promise<void>;
    recv(peer:number, tag:number, into?:ZeusReceive):Promise<Uint8Array>;
    sendrecv(to:number, tag:number, data:ArrayBufferView, from:number, inTag:number, into?:ZeusReceive):Promise<Uint8Array>;
    isend(peer:number, tag:number, data:ArrayBufferView):ZeusTransfer|null;
    irecv(peer:number, tag:number, into:ZeusReceive):ZeusTransfer|null;
    test(request:ZeusTransfer):ZeusResult|null;
    cancel(request:ZeusTransfer):boolean;
    wait(request:ZeusTransfer):Promise<ZeusResult>;
    waitAll(requests:ZeusTransfer[]):Promise<ZeusResult[]>;
    waitAny(requests:ZeusTransfer[]):Promise<{index:number, value:ZeusResult}>;
    barrier():Promise<void>;
    broadcast(root:number, tag:number, data?:ArrayBufferView):Promise<Uint8Array>;
    scatter(root:number, tag:number, data?:ArrayBufferView):Promise<Uint8Array>;
    gather(root:number, tag:number, data:ArrayBufferView):Promise<Uint8Array|void>;
    reduce(root:number, tag:number, data:ArrayBufferView,
        combine:(target:Uint8Array, source:Uint8Array, rank:number)=>void):Promise<Uint8Array|void>;
    finalize():void;
}
interface ZeusInputTick {
    sequence:bigint;
    timestamp:number;
    gamepads:(Gamepad|null)[];
    sensors:{x:number, y:number, z:number, timestamp:number}[];
    events:Event[];
}
declare const Zeus: {
    canvas:HTMLCanvasElement;
    loading(fraction:number):void;
    attract():boolean;
    exit():void;
    setScaling(mode:number):boolean;
    startup<T>(prepare:()=>T|Promise<T>):Promise<T>;
    nextAnimationFrame(options?:ZeusWait):Promise<number>;
    Buffer:new(data:ZeusBytes)=>ZeusBuffer;
    BufferBuilder:new()=>ZeusBufferBuilder;
    fetchBuffer(path:string):Promise<ZeusBuffer>;
    fetchByteLength(path:string):Promise<number>;
    compress(format:ZeusFormat,data:ZeusInput):Promise<Uint8Array>;
    decompress(format:ZeusFormat,data:ZeusInput):Promise<Uint8Array>;
    createInputReader():ZeusInputReader;
    waitInputTick(options?:ZeusWait):Promise<ZeusInputTick|null>;
    readInputTick():ZeusInputTick|null;
    fetchRange(path:string, offset:number|bigint, count:number):Promise<Uint8Array>;
    wasm(path:string, imports?:WebAssembly.Imports):Promise<WebAssembly.Instance>;
    saves:{
        read(path:string):Promise<Uint8Array>;
        write(path:string, data:string|ZeusInput):Promise<void>;
        remove(path:string, options?:{recursive?:boolean}|boolean):Promise<void>;
        estimate():Promise<{usage:number,quota:number}>;
        mkdir(path:string):Promise<number>;
        list(path:string):Promise<Uint8Array>;
    };
    texture:{
        info(path:string):Promise<{format:GPUTextureFormat,width:number,height:number,
            mipLevelCount:number,layers:number,faces:number,blockSize:number}>;
        image(path:string,level?:number,layer?:number):Promise<Uint8Array>;
        load(device:GPUDevice,path:string,usage?:GPUTextureUsageFlags):Promise<GPUTexture>;
    };
    sprite:{
        NEAREST:1; REPEAT:2; PREMULTIPLIED:4; NORMAL:0; ADD:16; MULTIPLY:32; SCREEN:48;
        prepare(format?:GPUTextureFormat,flags?:number):boolean;
        place(m:ZeusTransform,x:number,y:number,w:number,h:number):ZeusTransform;
        nineSlice(m:ZeusTransform,options:{x?:number,y?:number,width:number,height:number,frame?:number[],
            pixelWidth:number,pixelHeight:number,left?:number,right?:number,top?:number,bottom?:number,
            tint?:number,flags?:number}):ZeusSprite[];
    };
    vector:{
        ADDITIVE:1; LOAD:2; RESET:4; ALIASED:8; RGB:0; GREEN:16; AMBER:32; WHITE:48;
        prepare(format?:GPUTextureFormat):boolean;
        fromSVG(svg:string, replace?:ZeusVector):ZeusVector;
        fromFile(data:ArrayBuffer|ArrayBufferView):ZeusVector;
        findPart(scene:ZeusVector, name:string):number;
        release(scene:ZeusVector):void;
        begin(clear?:number, style?:ZeusStyle):ZeusBatch;
    };
    mpi?:ZeusMPI;
};

interface GPUDevice {
    createShaderModule(descriptor:{code:ZeusBytes,label?:string}):GPUShaderModule;
}
interface GPUObjectBase { release():void }
interface GPUQueue {
    writeBufferAsync(buffer:GPUBuffer, offset:number, data:ZeusInput, start?:number, size?:number):Promise<void>;
    writeTextureAsync(to:GPUTexelCopyTextureInfo, data:ZeusInput, layout:GPUTexelCopyBufferLayout, size:GPUExtent3D):Promise<void>;
}
interface GPUCanvasContext {
    configureAsync(config:GPUCanvasConfiguration):Promise<void>;
    getCapabilities():{formats:GPUTextureFormat[],usages:GPUTextureUsageFlags,presentModes:string[],alphaModes:string[]};
}
interface ZeusFontData {
    family:string; fullName:string; postscriptName:string; style:string;
    blob():Promise<Blob>;
}
declare function queryLocalFonts():Promise<ZeusFontData[]>;
interface Navigator {
    readonly keyboard:{getLayoutMap():Promise<Map<string,string>>};
    readonly virtualKeyboard:EventTarget & {show():void,hide():void,boundingRect:DOMRectReadOnly};
}
interface ZeusReading {x:number;y:number;z:number;timestamp:number}
declare class Accelerometer extends EventTarget {
    readonly activated:boolean; readonly hasReading:boolean;
    readonly x:number|null; readonly y:number|null; readonly z:number|null; readonly timestamp:number|null;
    start():void; stop():void; read():ZeusReading|null;
    onreading:((event:Event)=>void)|null;
    onactivate:((event:Event)=>void)|null;
    onerror:((event:Event & {error:Error})=>void)|null;
}
declare class Gyroscope extends Accelerometer {}
interface CompressionStream {
    write(data:ZeusInput):Promise<void>; read(room?:number):Promise<Uint8Array>;
    close():Promise<void>; cancel():Promise<void>;
}
interface DecompressionStream extends CompressionStream {}
interface AudioNode { dispose():void }
interface AudioScheduledSourceNode { ended(options?:ZeusWait):Promise<boolean> }
interface AudioContext {
    createBufferAsync(channels:number,frames:number,rate:number):Promise<AudioBuffer>;
    createPeriodicWaveAsync(real:ArrayLike<number>,imag:ArrayLike<number>,options?:PeriodicWaveConstraints):Promise<PeriodicWave>;
    decodeAudioData(data:ZeusInput):Promise<AudioBuffer>;
    release():void;
}
interface AudioBuffer {release():void}
interface PeriodicWave {release():void}
interface ConvolverNode {setBufferAsync(buffer:AudioBuffer|null):Promise<void>}
type ZeusAudioContextConstructor = typeof AudioContext & {createAsync():Promise<AudioContext>};
type ZeusDecoderConstructor = typeof VideoDecoder & {
    createQueued():VideoDecoder;
    new(options:{queued:true}):VideoDecoder;
    probe(data:ZeusBytes):ZeusVideoConfig;
};
interface ZeusVideoConfig {
    codec:string; codedWidth:number; codedHeight:number; maxDecodeThreads?:number;
    profile?:number;level?:number;tier?:number;monochrome?:boolean;rotation?:number;flip?:boolean;
    optimizeForLatency?:boolean;
    colorSpace?:{matrix?:number,transfer?:number,primaries?:number,fullRange?:boolean};
}
interface VideoDecoder {
    configure(config:ZeusVideoConfig):void;
    nextFrame():VideoFrame|null;
    nextFrameAsync(options?:ZeusWait):Promise<VideoFrame|null>;
    decodeReady(options?:ZeusWait):Promise<null>;
}
interface VideoFrame {
    readonly chromaSamplePosition:number;
    layout(options?:{format?:string}):{layout:PlaneLayout[],size:number,format:string};
    copyToTexture(queue:GPUQueue,destination:GPUTexelCopyTextureInfo):Promise<void>;
    copyPlaneToTexture(plane:number,queue:GPUQueue,destination:GPUTexelCopyTextureInfo):Promise<void>;
}
declare module "zeus:av1" {
    export class AV1Reader {
        private constructor();
        static open(path:string):Promise<AV1Reader>;
        readonly config:ZeusVideoConfig;
        readonly length:number;
        read():Promise<EncodedVideoChunk|null>;
        seek(timeUs:number):Promise<number>;
        close():void;
        [Symbol.asyncIterator]():AsyncIterableIterator<EncodedVideoChunk>;
    }
}

declare module "zeus:pixi" {
    export type Color = number|string;
    export interface XY {x:number;y:number}
    export class Point {
        constructor(x?:number,y?:number);
        x:number; y:number;
        set(x?:number,y?:number):this; copyFrom(p:XY):this; copyTo<T extends XY>(p:T):T;
        equals(p:XY):boolean; clone():Point;
    }
    export class Rectangle {
        constructor(x?:number,y?:number,width?:number,height?:number);
        x:number; y:number; width:number; height:number;
        readonly left:number; readonly top:number; readonly bottom:number; readonly right:number;
        contains(x:number,y:number):boolean;
    }
    export class Matrix {
        constructor(a?:number,b?:number,c?:number,d?:number,tx?:number,ty?:number);
        a:number; b:number; c:number; d:number; tx:number; ty:number;
        append(m:Matrix):this; translate(x:number,y:number):this; scale(x:number,y?:number):this;
        rotate(angle:number):this; identity():this; clone():Matrix; array():ZeusTransform;
        apply(p:XY):Point; applyInverse(p:XY):Point;
    }
    export const UPDATE_PRIORITY:{INTERACTION:50,HIGH:25,NORMAL:0,LOW:-25,UTILITY:-50};
    export class Ticker {
        static shared:Ticker;
        constructor(autoStart?:boolean);
        deltaTime:number; deltaMS:number; elapsedMS:number; FPS:number; lastTime:number;
        speed:number; minFPS:number; maxFPS:number; started:boolean; autoStart:boolean;
        add(fn:(ticker:Ticker)=>void,context?:unknown,priority?:number):this;
        addOnce(fn:(ticker:Ticker)=>void,context?:unknown,priority?:number):this;
        remove(callbackOrContext:unknown,context?:unknown):this;
        start():void; stop():void; update(now?:number):void; destroy():void;
    }
    export interface SourceOptions {scaleMode?:"nearest"|"linear";addressMode?:"repeat"|"clamp-to-edge";premultiplied?:boolean}
    export class TextureSource {
        constructor(gpu:GPUTexture,options?:SourceOptions);
        gpu:GPUTexture; width:number; height:number; scaleMode:string; addressMode:string;
        premultiplied:boolean; destroy():void;
    }
    export class Texture {
        constructor(options?:TextureSource|{source:TextureSource,frame?:Rectangle,orig?:Rectangle,
            trim?:Rectangle,rotate?:number,defaultAnchor?:XY});
        static WHITE:Texture; static EMPTY:Texture;
        static from(id:string|Texture):Texture;
        source:TextureSource; frame:Rectangle; orig:Rectangle; trim?:Rectangle; rotate:number;
        trimmed:boolean; width:number; height:number; defaultAnchor:Point;
        destroy(destroySource?:boolean):void;
    }
    export class RenderTexture extends Texture {
        static create(options?:{width?:number,height?:number}):RenderTexture;
    }
    export class Spritesheet {
        constructor(texture:Texture,data:object|string);
        texture:Texture; data:object;
        textures:Record<string,Texture>; animations:Record<string,Texture[]>;
        parse():Promise<Record<string,Texture>>;
    }
    export interface TextStyle {
        fontFamily?:string; fontSize?:number; fill?:Color; wordWrap?:boolean;
        wordWrapWidth?:number; align?:"left"|"center"|"right"; letterSpacing?:number;
    }
    export interface Glyph {x:number;y:number;w:number;h:number;u:number;v:number;uw:number;vh:number;page:number}
    export class BitmapFont {
        constructor(text:string);
        pages:Texture[]; files:string[]; fontFamily:string; size:number; lineHeight:number; base:number;
        chars:Map<number,Record<string,number>>; kernings:Map<number,number>;
        layout(text:string,style?:TextStyle):{width:number,height:number,glyphs:Glyph[]};
    }
    export type Asset = Texture|Spritesheet|BitmapFont;
    export const Assets:{
        add(entry:{alias:string,src:string}):void;
        get<T extends Asset=Texture>(id:string):T|undefined;
        load<T extends Asset=Texture>(id:string):Promise<T>;
        load(ids:string[]):Promise<Record<string,Asset>>;
        unload(id:string):Promise<void>;
    };
    export interface ContainerOptions {
        x?:number; y?:number; position?:XY; scale?:XY|number; pivot?:XY; skew?:XY;
        rotation?:number; angle?:number; alpha?:number; tint?:Color; label?:string; visible?:boolean;
        renderable?:boolean; children?:Container[]; sortableChildren?:boolean; zIndex?:number;
        blendMode?:"normal"|"inherit"|"add"|"multiply"|"screen";
    }
    export class Container {
        constructor(options?:ContainerOptions);
        x:number; y:number; position:Point; scale:Point; pivot:Point; skew:Point; angle:number; rotation:number;
        label:string; alpha:number; tint:Color; visible:boolean; renderable:boolean; sortableChildren:boolean;
        blendMode:string; zIndex:number; parent:Container|null; children:Container[]; destroyed:boolean;
        width:number; height:number; worldAlpha:number; localTransform:Matrix; worldTransform:Matrix;
        getSize():{width:number,height:number}; setSize(w:number,h?:number):void;
        addChild<T extends Container>(first:T,...others:Container[]):T;
        addChildAt<T extends Container>(child:T,index:number):T;
        removeChild<T extends Container>(first:T,...others:Container[]):T;
        removeChildAt(index:number):Container|null; removeChildren(start?:number,end?:number):Container[];
        getChildAt(index:number):Container|null; getChildIndex(child:Container):number;
        setChildIndex(child:Container,index:number):void; getChildByLabel(label:string,deep?:boolean):Container|null;
        removeFromParent():void; getGlobalPosition():Point; toGlobal(p:XY):Point; toLocal(p:XY,from?:Container):Point;
        getLocalBounds():Rectangle; getBounds():Rectangle; updateLocalTransform():Matrix;
        destroy(options?:boolean|{children?:boolean}):void;
        draw(renderer:Renderer,tint:number,blend:string):void;
    }
    export interface SpriteOptions extends ContainerOptions {
        anchor?:number|XY; texture?:Texture; width?:number; height?:number;
    }
    export class Sprite extends Container {
        constructor(options?:Texture|SpriteOptions);
        texture:Texture; anchor:Point;
        static from(id:string|Texture):Sprite;
    }
    export class AnimatedSprite extends Sprite {
        constructor(options:Texture[]|SpriteOptions&{textures:Texture[],animationSpeed?:number,loop?:boolean});
        textures:Texture[]; playing:boolean; loop:boolean; animationSpeed:number;
        readonly currentFrame:number; readonly totalFrames:number;
        play():void; stop():void; gotoAndPlay(frame:number):void; gotoAndStop(frame:number):void; update(t:Ticker):void;
        onLoop?:()=>void; onComplete?:()=>void; onFrameChange?:(frame:number)=>void;
    }
    export class TilingSprite extends Container {
        constructor(options:SpriteOptions&{tilePosition?:XY,tileScale?:XY|number});
        texture:Texture; anchor:Point; tilePosition:Point; tileScale:Point;
    }
    export class NineSliceSprite extends Container {
        constructor(options:SpriteOptions&{topHeight?:number,leftWidth?:number,rightWidth?:number,bottomHeight?:number});
        texture:Texture; anchor:Point; topHeight:number; leftWidth:number; rightWidth:number; bottomHeight:number;
    }
    export class Particle {
        constructor(options:Texture|Partial<Particle>);
        texture:Texture; x:number; y:number; scaleX:number; scaleY:number; anchorX:number; anchorY:number;
        alpha:number; rotation:number; tint:Color;
    }
    export class ParticleContainer extends Container {
        particleChildren:Particle[]; addParticle(p:Particle):Particle; removeParticle(p:Particle):Particle; removeParticles():void;
    }
    export class BitmapText extends Container {
        constructor(options:ContainerOptions&{text:string,style:TextStyle,anchor?:XY|number});
        text:string; style:TextStyle; anchor:Point;
    }
    export class Graphics extends Container {
        clear():this; moveTo(x:number,y:number):this; lineTo(x:number,y:number):this;
        quadraticCurveTo(a:number,b:number,x:number,y:number):this;
        bezierCurveTo(a:number,b:number,c:number,d:number,x:number,y:number):this;
        arc(x:number,y:number,r:number,from:number,to:number,ccw?:boolean):this; closePath():this;
        rect(x:number,y:number,w:number,h:number):this;
        roundRect(x:number,y:number,w:number,h:number,r?:number):this;
        circle(x:number,y:number,r:number):this; ellipse(x:number,y:number,rx:number,ry:number):this;
        poly(points:number[]|XY[]|number[][],close?:boolean):this; scene():ZeusVector;
        fill(style?:Color|{color?:Color,alpha?:number}):this;
        stroke(style?:Color|{color?:Color,alpha?:number,width?:number}):this;
    }
    export class Renderer {
        device:GPUDevice; canvas:HTMLCanvasElement; surface:GPUCanvasContext;
        readonly width:number; readonly height:number; screen:Rectangle; background:{color:Color,alpha:number};
        antialias:boolean; resize(width:number,height:number):Promise<void>;
        render(options:Container|{container:Container,target?:RenderTexture,clear?:boolean}):void;
        sprite(source:TextureSource,item:ZeusSprite):void; drawing(id:ZeusVector,m:Matrix,tint:number):void;
    }
    export class Application {
        stage:Container; renderer:Renderer; screen:Rectangle; ticker:Ticker; canvas:HTMLCanvasElement;
        init(options?:{width?:number,height?:number,background?:Color,backgroundAlpha?:number,
            autoStart?:boolean,antialias?:boolean}):Promise<void>;
        start():void; stop():void; render():void; destroy(options?:boolean|{children?:boolean}):void;
    }
}
