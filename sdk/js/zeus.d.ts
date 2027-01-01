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
interface ZeusPhysicsCommand {
    op: number; id?: number; a?: number; b?: number; kind?: number;
    flags?: number; offset?: number; len?: number;
    p?: number[]; q?: number[]; v?: number[]; w?: number[]; params?: number[];
}
interface ZeusPhysicsResult {
    status: number; id: number; a: number; b: number;
    p: Float32Array; q: Float32Array; v: Float32Array; w: Float32Array;
}
interface ZeusPhysicsFrame {
    tick: number; time: number; dropped: number; step: number; count: number;
    particles: number; lines: number; hz: number; queue: number; lostEvents: number;
    error: number; active: number;
}
interface ZeusPhysicsWorld {
    readonly id: number;
    readonly dimension: 2 | 3;
    run(hz: number): Promise<ZeusPhysicsResult[]>;
    flush(): Promise<ZeusPhysicsResult[]>;
    pause(): Promise<ZeusPhysicsResult[]>;
    setContactHook(module: string | null): Promise<void>;
    submit(commands: ZeusPhysicsCommand[], steps?: number, data?: Float32Array): Promise<ZeusPhysicsResult[]>;
    step(count?: number): Promise<ZeusPhysicsResult[]>;
    read(room?: number): ZeusPhysicsFrame & { bodies: {
        id: number; flags: number; position: Float32Array;
        rotation: Float32Array; velocity: Float32Array; angularVelocity: Float32Array;
        previous: Float32Array; rotation0: Float32Array;
    }[] };
    lines(room?: number): ZeusPhysicsFrame & { segments: {
        from: Float32Array; to: Float32Array; color: Float32Array;
    }[] };
    particles(room?: number): ZeusPhysicsFrame & { points: {
        id: number; index: number; position: Float32Array;
    }[] };
    events(room?: number): {
        tick: number; kind: number; a: number; b: number; flags: number; value: Float32Array;
    }[];
    snapshot(): Promise<{restore(): ZeusPhysicsWorld; free(): void}>;
    close(): void;
}
interface ZeusContact {
    readonly kind: number; readonly a: number; readonly b: number;
    readonly bodyA: number; readonly bodyB: number;
    readonly normal: number[]; readonly point: number[];
    tangent: number[]; friction: number; restitution: number; accept: 0 | 1 | 2;
}
declare const Zeus: {
    readonly physics: {
        World: new (dimension: 2 | 3) => ZeusPhysicsWorld;
        readonly call: Readonly<{
            NEW: 1; FREE: 2; SUBMIT: 3; POLL: 4;
            RESULTS: 5; RELEASE: 6; READ: 7; EVENTS: 8;
            CAPTURE: 9; RESTORE: 10; LINES: 11; PARTICLES: 12;
            HOOK: 13;
        }>;
        readonly status: Readonly<{
            OK: 0; PENDING: 1; INVALID: 2; STALE: 3;
            FULL: 4; MEMORY: 5; BUSY: 6; FAILED: 7;
            CLOSED: 8; NOT_FOUND: 9; HOOK_FAILED: 10; UNSUPPORTED: 11;
        }>;
        readonly op: Readonly<{
            GRAVITY: 1; RUN: 2; PAUSE: 3; TIMESTEP: 4;
            BODY: 5; COLLIDER: 6; REMOVE: 7; POSE: 8;
            VELOCITY: 9; IMPULSE: 10; FORCE: 11; KINEMATIC: 12;
            SLEEP: 13; GET: 14; JOINT: 15; MOTOR: 16;
            IK: 17; DETECT: 18; RAY: 19; PROJECT: 20;
            SHAPE_CAST: 21; INTERSECT: 22; CONTACT: 23; SOFT: 24;
            PIN: 25; TEAR: 26; PARTICLE: 27; CHARACTER: 28;
            MOVE: 29; PID: 30; CORRECT: 31; VEHICLE: 32;
            WHEEL: 33; DRIVE: 34; DEBUG: 35; TUNE: 36;
            SOFT_TARGET: 37; SOFT_IMPULSE: 38; ATTACH: 39; TORQUE: 40;
            RESET: 41; WHEEL_STATE: 42; LIMITS: 43; SET_FLAGS: 44;
            SHAPE: 45; CUT: 46; MATERIAL: 47; AABB: 48;
            VOLUME: 49; GROUPS: 50;
        }>;
        readonly kind: Readonly<{
            DYNAMIC: 0; FIXED: 1; POSITION: 2; VELOCITY: 3;
            BALL: 1; BOX: 2; CAPSULE: 3; CYLINDER: 4;
            CONE: 5; HULL: 6; MESH: 7; HEIGHTFIELD: 8;
            VOXELS: 9; COMPOUND: 10; LINE: 11; HALFSPACE: 12;
            HINGE: 1; SLIDER: 2; WELD: 3; SPRING: 4;
            ROPE: 5; SPHERICAL: 6; SOFT_ROPE: 1; GRID: 2;
            CLOTH: 3; VOLUME: 4; START: 1; STOP: 2;
            FORCE: 3; TEAR: 4; FILTER: 5; SENSOR: 6;
            MODIFY: 7;
        }>;
        readonly flag: Readonly<{
            CCD: 1; NO_SLEEP: 2; LOCK_ROTATION: 4; SENSOR: 8;
            EVENTS: 16; FORCES: 32; HOOKS: 64; MULTIBODY: 128;
            LIMITS: 256; FEM: 512; STREAM: 1024; AT_POINT: 2048;
            EXCLUDE_SENSORS: 4096; PD: 8192; SLEEPING: 16384;
        }>;
    };
    canvas:HTMLCanvasElement;
    movieTracks(path:string):Promise<Uint8Array>;
    gpuMemory():{budget:bigint,used:bigint,available:bigint,device:bigint,shared:boolean};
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
interface StreamingAudioSource extends AudioNode {
    play():void; pause():void; seek(seconds:number):void; loop:boolean;
    readonly position:number; readonly duration:number;
    readonly state:"closed"|"paused"|"playing"|"ended"|"error";
    ended(options?:ZeusWait):Promise<boolean>; release():void;
}
interface AudioContext {
    openStream(path:string,options?:{track?:number}):Promise<StreamingAudioSource>;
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
    export class MoviePlayer {
        private constructor();
        static open(path:string,context:AudioContext,options?:{audioTrack?:number,subtitleTrack?:number}):Promise<MoviePlayer>;
        readonly audioTracks:string[]; readonly subtitleTracks:{language:string,cues:{start:number,end:number,text:string}[]}[];
        readonly audio?:StreamingAudioSource; readonly audioTrack:number; subtitleTrack:number;
        readonly position:number; readonly duration:number; readonly subtitle:string; readonly ended:boolean;
        loop:boolean; play():void; pause():void; seek(seconds:number):Promise<void>; selectAudio(track:number):Promise<void>;
        update():VideoFrame|null; close():void;
    }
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

/** Three.js r188 subset supplied by the player. See sdk/three.json. */
declare module "three" {
    export const REVISION:"188", FrontSide:0, DoubleSide:2, LoopOnce:2200, LoopRepeat:2201, LoopPingPong:2202;
    export const NoColorSpace:"", SRGBColorSpace:"srgb", LinearSRGBColorSpace:"srgb-linear", EquirectangularReflectionMapping:303;
    export const RepeatWrapping:1000, ClampToEdgeWrapping:1001, MirroredRepeatWrapping:1002;
    export const NearestFilter:1003, NearestMipmapNearestFilter:1004, NearestMipmapLinearFilter:1005;
    export const LinearFilter:1006, LinearMipmapNearestFilter:1007, LinearMipmapLinearFilter:1008;
    export const WebGPUCoordinateSystem:2001;
    export type ColorRepresentation = number|string|Color;
    export class Color {
        constructor(color?:ColorRepresentation);
        constructor(r:number,g:number,b:number);
        r:number; g:number; b:number; readonly isColor:true;
        set(color:ColorRepresentation):this; setHex(hex:number):this; getHex():number;
        setRGB(r:number,g:number,b:number):this; clone():Color;
    }
    export class Vector2 {
        constructor(x?:number,y?:number);
        x:number; y:number; set(x:number,y:number):this; setScalar(s:number):this; toArray():number[];
    }
    export class Vector3 {
        constructor(x?:number,y?:number,z?:number);
        x:number; y:number; z:number; set(x:number,y:number,z:number):this; setScalar(s:number):this;
        add(v:Vector3):this; sub(v:Vector3):this; multiplyScalar(s:number):this;
        dot(v:Vector3):number; length():number; normalize():this; applyMatrix4(m:Matrix4):this;
        clone():Vector3; toArray():number[];
    }
    export class Euler {
        constructor(x?:number,y?:number,z?:number,order?:string);
        x:number; y:number; z:number; order:string; set(x:number,y:number,z:number,order?:string):this;
    }
    export class Quaternion {
        constructor(x?:number,y?:number,z?:number,w?:number);
        x:number; y:number; z:number; w:number;
        set(x:number,y:number,z:number,w:number):this; setFromAxisAngle(axis:Vector3,angle:number):this;
        toArray():number[];
    }
    export class Matrix4 {
        elements:number[]; multiply(m:Matrix4):this; clone():Matrix4;
    }
    export class Object3D {
        readonly isObject3D:true; readonly isMesh?:boolean; readonly isSkinnedMesh?:boolean; readonly isBone?:boolean;
        readonly type:string; name:string; readonly position:Vector3; readonly quaternion:Quaternion;
        readonly rotation:Euler; readonly scale:Vector3; parent:Object3D|null; children:Object3D[];
        matrixWorld:Matrix4; visible:boolean; castShadow:boolean; receiveShadow:boolean;
        add(...children:Object3D[]):this; remove(...children:Object3D[]):this;
        traverse(callback:(object:Object3D)=>void):void; getObjectByName(name:string):Object3D|undefined;
        clone(recursive?:boolean):this; lookAt(x:number,y:number,z:number):void; lookAt(target:Vector3):void;
        updateMatrixWorld(force?:boolean):void; getWorldPosition(target:Vector3):Vector3;
    }
    export class Group extends Object3D { readonly isGroup:true }
    export class Scene extends Object3D {
        background:Color|null; environment:Texture|null; environmentIntensity:number;
    }
    export class PerspectiveCamera extends Object3D {
        constructor(fov?:number,aspect?:number,near?:number,far?:number);
        fov:number; aspect:number; near:number; far:number; projectionMatrix:Matrix4; updateProjectionMatrix():void;
    }
    export class OrthographicCamera extends Object3D {
        constructor(left?:number,right?:number,top?:number,bottom?:number,near?:number,far?:number);
        left:number; right:number; top:number; bottom:number; near:number; far:number;
        projectionMatrix:Matrix4; updateProjectionMatrix():void;
    }
    export class AmbientLight extends Object3D {
        constructor(color?:ColorRepresentation,intensity?:number);
        color:Color; intensity:number;
    }
    export class DirectionalLight extends Object3D {
        constructor(color?:ColorRepresentation,intensity?:number);
        color:Color; intensity:number; target:Object3D; shadow:{mapSize:Vector2,bias:number,camera:OrthographicCamera};
    }
    export class HemisphereLight extends Object3D {
        constructor(skyColor?:ColorRepresentation,groundColor?:ColorRepresentation,intensity?:number);
        color:Color; intensity:number; groundColor:Color;
    }
    export class PointLight extends Object3D {
        constructor(color?:ColorRepresentation,intensity?:number,distance?:number,decay?:number);
        color:Color; intensity:number; distance:number; decay:number;
    }
    export class SpotLight extends Object3D {
        constructor(color?:ColorRepresentation,intensity?:number,distance?:number,angle?:number,penumbra?:number,decay?:number);
        color:Color; intensity:number; distance:number; decay:number; target:Object3D; angle:number; penumbra:number;
    }
    export class Box3 {
        constructor(min?:Vector3,max?:Vector3);
        min:Vector3; max:Vector3; setFromObject(o:Object3D,precise?:boolean):this;
        getSize(target:Vector3):Vector3; getCenter(target:Vector3):Vector3; isEmpty():boolean;
    }
    export type TypedArray = Float32Array|Float64Array|Uint8Array|Uint8ClampedArray|Uint16Array|Uint32Array|Int8Array|Int16Array|Int32Array;
    export class BufferAttribute {
        constructor(array:TypedArray,itemSize:number,normalized?:boolean);
        array:TypedArray; itemSize:number; count:number; version:number; set needsUpdate(value:boolean);
        setX(index:number,value:number):this; setXYZ(index:number,x:number,y:number,z:number):this;
    }
    export class BufferGeometry {
        index:BufferAttribute|null; attributes:Record<string,BufferAttribute>;
        setAttribute(name:string,attribute:BufferAttribute):this; setIndex(index:BufferAttribute|number[]|null):this;
        dispose():void;
    }
    export class BoxGeometry extends BufferGeometry {
        constructor(width?:number,height?:number,depth?:number,widthSegments?:number,heightSegments?:number,depthSegments?:number);
    }
    export class PlaneGeometry extends BufferGeometry {
        constructor(width?:number,height?:number,widthSegments?:number,heightSegments?:number);
    }
    export class SphereGeometry extends BufferGeometry {
        constructor(radius?:number,widthSegments?:number,heightSegments?:number,phiStart?:number,phiLength?:number,thetaStart?:number,thetaLength?:number);
    }
    export class CylinderGeometry extends BufferGeometry {
        constructor(top?:number,bottom?:number,height?:number,radialSegments?:number,heightSegments?:number,openEnded?:boolean,thetaStart?:number,thetaLength?:number);
    }
    export class ConeGeometry extends BufferGeometry {
        constructor(radius?:number,height?:number,radialSegments?:number,heightSegments?:number,openEnded?:boolean,thetaStart?:number,thetaLength?:number);
    }
    export class TorusGeometry extends BufferGeometry {
        constructor(radius?:number,tube?:number,radialSegments?:number,tubularSegments?:number,arc?:number,thetaStart?:number,thetaLength?:number);
    }
    export class Texture {
        constructor(image?:unknown);
        image:{width:number,height:number}; colorSpace:string; mapping:number; flipY:boolean;
        wrapS:number; wrapT:number; minFilter:number; magFilter:number;
        set needsUpdate(value:boolean); dispose():void;
    }
    export class RenderTarget {
        constructor(width?:number,height?:number);
        texture:Texture; width:number; height:number; setSize(width:number,height:number):void; dispose():void;
    }
    export interface MaterialOptions {
        color?:ColorRepresentation; opacity?:number; alphaTest?:number; transparent?:boolean;
        side?:number; map?:Texture|null; aoMap?:Texture|null; aoMapIntensity?:number; vertexColors?:boolean;
    }
    export interface StandardOptions extends MaterialOptions {
        emissive?:ColorRepresentation; emissiveIntensity?:number; metalness?:number; roughness?:number; normalScale?:Vector2;
        normalMap?:Texture|null; emissiveMap?:Texture|null; roughnessMap?:Texture|null; metalnessMap?:Texture|null;
    }
    export interface MaterialProperties {
        name:string; visible:boolean; color:Color; opacity:number; alphaTest:number; transparent:boolean; side:number;
        map:Texture|null; aoMap:Texture|null; aoMapIntensity:number; vertexColors:boolean;
        set needsUpdate(value:boolean); clone():this; dispose():void;
    }
    export interface MeshBasicMaterial extends MaterialProperties {}
    export class MeshBasicMaterial {
        constructor(options?:MaterialOptions);
        readonly isMeshBasicMaterial:true;
    }
    export interface MeshStandardMaterial extends MaterialProperties {}
    export class MeshStandardMaterial {
        constructor(options?:StandardOptions);
        readonly isMeshStandardMaterial:true;
        emissive:Color; emissiveIntensity:number; metalness:number; roughness:number; normalMap:Texture|null; normalScale:Vector2;
        roughnessMap:Texture|null; metalnessMap:Texture|null; emissiveMap:Texture|null;
    }
    export type MeshMaterial = MeshBasicMaterial|MeshStandardMaterial;
    export class Mesh<G extends BufferGeometry=BufferGeometry,M extends MeshMaterial=MeshMaterial> extends Object3D {
        constructor(geometry?:G,material?:M);
        readonly isMesh:true; geometry:G; material:M;
    }
    export class Bone extends Object3D { readonly isBone:true }
    export class Skeleton {
        constructor(bones?:Bone[],inverseBindMatrices?:Matrix4[]);
        bones:Bone[]; boneInverses:Matrix4[]; getBoneByName(name:string):Bone|undefined;
    }
    export class SkinnedMesh extends Mesh {
        readonly isSkinnedMesh:true; skeleton:Skeleton; bind(skeleton:Skeleton,bindMatrix?:Matrix4):void;
    }
    export class AnimationClip {
        constructor(name?:string,duration?:number,tracks?:unknown[]);
        name:string; duration:number;
    }
    export class AnimationMixer {
        constructor(root:Object3D);
        clipAction(clip:AnimationClip,root?:Object3D):AnimationAction;
        update(seconds:number):this; setTime(seconds:number):this; stopAllAction():this;
    }
    export class AnimationAction {
        constructor(mixer:AnimationMixer,clip:AnimationClip,root?:Object3D);
        paused:boolean; time:number; timeScale:number; weight:number;
        play():this; stop():this; reset():this; setLoop(mode:number,repetitions:number):this;
        setEffectiveTimeScale(value:number):this; setEffectiveWeight(value:number):this;
        crossFadeFrom(other:AnimationAction,seconds:number,warp?:boolean):this;
        crossFadeTo(other:AnimationAction,seconds:number,warp?:boolean):this;
    }
    export class TextureLoader {
        loadAsync(path:string,onProgress?:(e:ProgressEvent)=>void):Promise<Texture>;
        load(path:string,onLoad?:(texture:Texture)=>void,onProgress?:(e:ProgressEvent)=>void,onError?:(e:unknown)=>void):Texture;
    }
}
declare module "three/webgpu" {
    export * from "three";
    import {Object3D,PerspectiveCamera,OrthographicCamera,RenderTarget,Vector2} from "three";
    export class WebGPURenderer {
        constructor(options?:{canvas?:HTMLCanvasElement});
        readonly domElement:HTMLCanvasElement; readonly coordinateSystem:number; readonly initialized:boolean;
        autoClear:boolean; shadowMap:{enabled:boolean}; readonly backend:{readonly device:GPUDevice|undefined};
        init():Promise<this>; dispose():Promise<void>;
        setSize(width:number,height:number,updateStyle?:boolean):void; getSize(out:Vector2):Vector2;
        setPixelRatio(value?:number):void; getPixelRatio():number; getDrawingBufferSize(out:Vector2):Vector2;
        setAnimationLoop(callback:((ms:number)=>void)|null):Promise<void>;
        getAnimationLoop():((ms:number)=>void)|null;
        setRenderTarget(target:RenderTarget|null):void; getRenderTarget():RenderTarget|null;
        render(scene:Object3D,camera:PerspectiveCamera|OrthographicCamera):void;
        encode(scene:Object3D,camera:PerspectiveCamera|OrthographicCamera,encoder:GPUCommandEncoder,target:GPUTexture,load?:boolean):void;
    }
}
declare module "three/addons/loaders/GLTFLoader.js" {
    import {Group,AnimationClip} from "three";
    export interface GLTF {scene:Group; scenes:Group[]; animations:AnimationClip[]}
    export class GLTFLoader {
        loadAsync(path:string,onProgress?:(e:ProgressEvent)=>void):Promise<GLTF>;
        parseAsync(data:ArrayBuffer|string,path?:string):Promise<GLTF>;
        load(path:string,onLoad:(model:GLTF)=>void,onProgress?:(e:ProgressEvent)=>void,onError?:(e:unknown)=>void):void;
    }
}

/** Bindings to the player's native 2D and 3D solvers. */
declare namespace ZeusRapier {
    type Vec2 = { x: number; y: number };
    type Vec3 = Vec2 & { z: number };
    type Quat = Vec3 & { w: number };
    type Vec<D> = D extends 2 ? Vec2 : Vec3;
    type Rot<D> = D extends 2 ? number : Quat;
    type Ang<D> = D extends 2 ? number : Vec3;
    type Coords<D> = D extends 2 ? [number,number] : [number,number,number];

    interface BodyDesc<D> {
        setTranslation(...p: Coords<D>): this;
        setRotation(q: Rot<D>): this;
        setLinvel(...v: Coords<D>): this;
        setAngvel(w: Ang<D>): this;
        setLinearDamping(x: number): this;
        setAngularDamping(x: number): this;
        setAdditionalMass(x: number): this;
        setGravityScale(x: number): this;
        setCcdEnabled(on: boolean): this;
        setSleeping(on: boolean): this;
        setCanSleep(on: boolean): this;
        lockRotations(): this;
    }
    interface Handle<D> {
        readonly handle: number;
        readonly world: World<D>;
        isValid(): boolean;
    }
    interface Filter<D> {exclude?: Body<D>; excludeSensors?: boolean}
    interface Body<D> extends Handle<D> {
        setFlags(options: {ccd?: boolean; lockRotation?: boolean; gravityScale?: number}): void;
        readonly handle: number;
        isValid(): boolean;
        isFixed(): boolean;
        isDynamic(): boolean;
        isKinematic(): boolean;
        isSleeping(): boolean;
        numColliders(): number;
        collider(i: number): Collider<D> | undefined;
        translation(): Vec<D>;
        rotation(): Rot<D>;
        linvel(): Vec<D>;
        angvel(): Ang<D>;
        setTranslation(t: Vec<D>, wake?: boolean): void;
        setRotation(q: Rot<D>, wake?: boolean): void;
        setLinvel(v: Vec<D>, wake?: boolean): void;
        setAngvel(w: Ang<D>, wake?: boolean): void;
        setNextKinematicTranslation(t: Vec<D>): void;
        setNextKinematicRotation(q: Rot<D>): void;
        applyImpulse(v: Vec<D>, wake?: boolean): void;
        applyImpulseAtPoint(v: Vec<D>, p: Vec<D>, wake?: boolean): void;
        addForce(v: Vec<D>, wake?: boolean): void;
        addForceAtPoint(v: Vec<D>, p: Vec<D>, wake?: boolean): void;
        applyTorqueImpulse(w: Ang<D>): void;
        addTorque(w: Ang<D>): void;
        resetForces(): void;
        sleep(): void;
        wakeUp(): void;
    }
    interface ColliderDesc<D> {
        setTranslation(...p: Coords<D>): this;
        setRotation(q: Rot<D>): this;
        setFriction(x: number): this;
        setRestitution(x: number): this;
        setDensity(x: number): this;
        setSensor(on: boolean): this;
        setActiveHooks(on: boolean): this;
        setActiveEvents(events: number): this;
        setContactForceEventThreshold(x: number): this;
    }
    interface Collider<D> extends Handle<D> {
        readonly handle: number;
        isValid(): boolean;
        parent(): Body<D> | null;
        friction(): number;
        restitution(): number;
        isSensor(): boolean;
        setFriction(n: number): void;
        setRestitution(n: number): void;
        setSensor(on: boolean): void;
        setCollisionGroups(groups: number): void;
    }
    interface Ray<D> {
        origin: Vec<D>;
        dir: Vec<D>;
        pointAt(time: number): Vec<D>;
    }
    interface Hit<D> {
        collider: Collider<D>;
        inside: boolean;
        point: Vec<D>;
        timeOfImpact: number;
        normal: Vec<D>;
    }
    interface Queue<D> {
        autoDrain: boolean;
        drainCollisionEvents(fn: (a: number, b: number, started: boolean) => void): void;
        drainContactForceEvents(fn: (event: {
            collider1(): number; collider2(): number;
            totalForce(): Vec<D>; totalForceMagnitude(): number;
        }) => void): void;
        clear(): void;
        free(): void;
    }
    interface World<D> {
        readonly hz: number;
        readonly error?: Error;
        run(hz?: number): Promise<void>;
        pause(): Promise<void>;
        setContactHook(module: string | null): Promise<void>;
        snapshot(): Promise<{ restore(): Promise<World<D>>; free(): void }>;
        getObject(id: number): Handle<D> | null;
        remove(object: Handle<D>): void;
        read(room?: number): ReturnType<ZeusPhysicsWorld["read"]>;
        events(room?: number): ReturnType<ZeusPhysicsWorld["events"]>;
        particles(room?: number): ReturnType<ZeusPhysicsWorld["particles"]>;
        debugRender(room?: number): ReturnType<ZeusPhysicsWorld["lines"]>;
        setDebug(on: boolean): void;
        tune(iterations: number, ccdSubsteps: number, lengthUnit?: number): void;
        detect(): Promise<void>;
        contactPair(first: Collider<D>, second: Collider<D>): Promise<{active: boolean; impulse: Vec<D>}>;
        projectPoint(point: Vec<D>, maxDistance: number, filter?: Filter<D>): Promise<Hit<D> | null>;
        castShape(shape: Handle<D>, p: Vec<D>, q: Rot<D>, v: Vec<D>, maxToi: number,
                  filter?: Filter<D>): Promise<Hit<D> | null>;
        intersectionWithShape(shape: Handle<D>, p: Vec<D>, q: Rot<D>, filter?: Filter<D>): Promise<Hit<D> | null>;
        intersectionWithAabb(min: Vec<D>, max: Vec<D>, filter?: Filter<D>): Promise<Hit<D> | null>;
        createShape(desc: ColliderDesc<D>): Handle<D>;
        createJoint(kind: number, a: Body<D>, b: Body<D>, options?: {
            anchor1?: Vec<D>; anchor2?: Vec<D>; axis?: Vec<D>; limits?: [number, number];
            multibody?: boolean; length?: number; stiffness?: number; damping?: number;
        }): Handle<D>;
        setMotor(joint: Handle<D>, position: number, velocity: number, stiffness: number,
                 damping: number, maxForce?: number, linear?: boolean): void;
        setLimits(joint: Handle<D>, min: number, max: number, linear?: boolean): void;
        solveIK(joint: Handle<D>, position: Vec<D>, rotation: Rot<D>): void;
        createCharacterController(offset?: number, up?: Vec<D>): Handle<D>;
        moveCharacter(controller: Handle<D>, shape: Handle<D>, position: Vec<D>,
                      rotation: Rot<D>, delta: Vec<D>, exclude?: Body<D>):
                      Promise<{translation: Vec<D>; grounded: boolean; collisions: number}>;
        createPidController(kp: number, ki: number, kd: number): Handle<D>;
        correct(controller: Handle<D>, body: Body<D>, position: Vec<D>, rotation: Rot<D>,
                velocity?: Vec<D>, angularVelocity?: Ang<D>): Promise<{linvel: Vec<D>; angvel: Ang<D>}>;
        createVehicleController(body: D extends 3 ? Body<3> : never): Handle<3>;
        addWheel(vehicle: Handle<3>, point: Vec3, direction: Vec3, axle: Vec3,
                 rest: number, radius: number, stiffness?: number): Promise<number>;
        drive(vehicle: Handle<3>, index: number, force: number, steering: number, brake: number): void;
        wheelState(vehicle: Handle<3>, index: number):
            Promise<{center: Vec3; rotation: number; speed: number; inContact: boolean}>;
        createSoftBody(kind: number, options: {
            origin: Vec<D>; span: Vec<D>; span2?: Vec<D>; columns: number; rows?: number;
            layers?: number; tearStrain?: number; tearForce?: number; fem?: boolean; stream?: boolean;
        }): Handle<D>;
        pinParticle(soft: Handle<D>, index: number, pinned?: boolean): void;
        attachParticle(soft: Handle<D>, index: number, body: Body<D>): void;
        setParticleTarget(soft: Handle<D>, index: number, position: Vec<D>): void;
        applyParticleImpulse(soft: Handle<D>, index: number, impulse: Vec<D>): void;
        tear(soft: Handle<D>, edge: number): void;
        cut(soft: Handle<D>, a: Vec<D>, b: Vec<D>, ...c: D extends 2 ? [] : [Vec3]): void;
        volume(soft: Handle<D>, factor?: number): Promise<number>;
        particle(soft: Handle<D>, index: number): Promise<{position: Vec<D>; velocity: Vec<D>; count: number}>;
        gravity: Vec<D>;
        timestep: number;
        readonly tick: number;
        readonly lostEvents: number;
        createRigidBody(desc: BodyDesc<D>): Body<D>;
        createCollider(desc: ColliderDesc<D> | Handle<D>, parent?: Body<D> | null): Collider<D>;
        getRigidBody(handle: number): Body<D> | null;
        getCollider(handle: number): Collider<D> | null;
        removeRigidBody(body: Body<D>): void;
        removeCollider(collider: Collider<D>): void;
        /** Publish edits and advance one timestep. Await before editing the same world. */
        step(queue?: Queue<D>, count?: number): Promise<void>;
        /** Publish pending edits without advancing time. */
        flush(): Promise<void>;
        castRay(ray: Ray<D>, maxToi: number, solid?: true, filter?: Filter<D>): Promise<Hit<D> | null>;
        castRayAndGetNormal(ray: Ray<D>, maxToi: number, solid?: true, filter?: Filter<D>): Promise<Hit<D> | null>;
        free(): void;
    }
    interface API<D> {
        readonly flag: typeof Zeus.physics.flag;
        readonly status: typeof Zeus.physics.status;
        readonly kind: typeof Zeus.physics.kind;
        readonly op: typeof Zeus.physics.op;
        World: new (gravity: Vec<D>) => World<D>;
        RigidBody: { prototype: Body<D> };
        RigidBodyDesc: {
            dynamic(): BodyDesc<D>;
            fixed(): BodyDesc<D>;
            kinematicPositionBased(): BodyDesc<D>;
            kinematicVelocityBased(): BodyDesc<D>;
        };
        Collider: { prototype: Collider<D> };
        ColliderDesc: {
            compound(children: ColliderDesc<D>[]): ColliderDesc<D>;
            halfspace(normal: Vec<D>): ColliderDesc<D>;
            heightfield(heights: Float32Array | number[], scale: Vec<D>, rows?: number): ColliderDesc<D>;
            voxels(cellSize: Vec<D>, points: Float32Array | number[]): ColliderDesc<D>;
            ball(radius: number): ColliderDesc<D>;
            cuboid(...halfExtents: Coords<D>): ColliderDesc<D>;
            capsule(halfHeight: number, radius: number): ColliderDesc<D>;
            convexHull(vertices: Float32Array | number[]): ColliderDesc<D>;
            polyline(vertices: Float32Array | number[]): ColliderDesc<D>;
            trimesh(vertices: Float32Array | number[], indices: Uint32Array | number[]): ColliderDesc<D>;
        } & (D extends 3 ? {
            cylinder(halfHeight: number, radius: number): ColliderDesc<3>;
            cone(halfHeight: number, radius: number): ColliderDesc<3>;
        } : {});
        Ray: new (origin: Vec<D>, dir: Vec<D>) => Ray<D>;
        EventQueue: new (autoDrain?: boolean) => Queue<D>;
        ActiveEvents: Readonly<{ NONE: 0; COLLISION_EVENTS: 1; CONTACT_FORCE_EVENTS: 2 }>;
    }
}

declare module "zeus:rapier2d" {
    const RAPIER: ZeusRapier.API<2>;
    export default RAPIER;
    export const flag: typeof RAPIER.flag;
    export const status: typeof RAPIER.status;
    export const kind: typeof RAPIER.kind;
    export const op: typeof RAPIER.op;
    export const World: typeof RAPIER.World;
    export const RigidBody: typeof RAPIER.RigidBody;
    export const RigidBodyDesc: typeof RAPIER.RigidBodyDesc;
    export const Collider: typeof RAPIER.Collider;
    export const ColliderDesc: typeof RAPIER.ColliderDesc;
    export const Ray: typeof RAPIER.Ray;
    export const EventQueue: typeof RAPIER.EventQueue;
    export const ActiveEvents: typeof RAPIER.ActiveEvents;
}

declare module "zeus:rapier3d" {
    const RAPIER: ZeusRapier.API<3>;
    export default RAPIER;
    export const flag: typeof RAPIER.flag;
    export const status: typeof RAPIER.status;
    export const kind: typeof RAPIER.kind;
    export const op: typeof RAPIER.op;
    export const World: typeof RAPIER.World;
    export const RigidBody: typeof RAPIER.RigidBody;
    export const RigidBodyDesc: typeof RAPIER.RigidBodyDesc;
    export const Collider: typeof RAPIER.Collider;
    export const ColliderDesc: typeof RAPIER.ColliderDesc;
    export const Ray: typeof RAPIER.Ray;
    export const EventQueue: typeof RAPIER.EventQueue;
    export const ActiveEvents: typeof RAPIER.ActiveEvents;
}

declare module "zeus:rapier" {
    export function rapier<D extends 2 | 3>(dimension: D): ZeusRapier.API<D>;
}
