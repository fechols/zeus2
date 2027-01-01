// Index the local file using bounded reads. Media data stays in ZCART until
// a sample is requested. All timestamps and durations exposed here use µs.
const UNIT=64<<20, LIMIT=1<<20;
function check(ok,message="Malformed AV1 container"){
    if(!ok)throw new TypeError(message);
}
function integer(x){check(Number.isSafeInteger(x));return x;}
function scale(n,a,b){check(b>0);return integer(Number(BigInt(n)*BigInt(a)/BigInt(b)));}
function insert(data,offset,part){
    check(data.length+part.length<=UNIT);
    const result=new Uint8Array(data.length+part.length);
    result.set(data.subarray(0,offset));result.set(part,offset);result.set(data.subarray(offset),offset+part.length);
    return result;
}
class File {
    constructor(path,size){
        this.path=path;this.size=size;this.samples=[];this.windows=[];this.colorSpace={};
    }
    async read(at,n){
        check(n>0&&n<=UNIT&&at>=0&&integer(at+n)<=this.size);
        if(n>65536)return Zeus.fetchRange(this.path,at,n);
        const i=this.windows.findIndex(w=>w.at<=at&&at+n<=w.at+w.bytes.length);
        const win=i>=0?this.windows.splice(i,1)[0]:
            {at,bytes:await Zeus.fetchRange(this.path,at,Math.min(65536,this.size-at))};
        this.windows.unshift(win);
        if(this.windows.length>6)this.windows.pop();
        return win.bytes.subarray(at-win.at,at-win.at+n);
    }
    add(at,n,timestamp,duration,key){
        check(this.samples.length<LIMIT&&n>0&&n<=UNIT&&at>=0&&integer(at+n)<=this.size);
        this.samples.push({at,n,timestamp:integer(timestamp),duration:duration<0?undefined:integer(duration),key});
    }
    async privateData(cursor){
        const header=await cursor.uint();
        check(header>>>24===0x81&&!(header&0x6000)&&cursor.left<=65536&&!this.extra,"Invalid AV1 configuration");
        if(cursor.left)this.extra=(await cursor.take(cursor.left)).slice();
    }
    async packet(s){
        let data=await this.read(s.at,s.n),sequence=false,delimiter=0;
        for(let i=0;i<data.length;){
            const start=i,h=data[i++];
            if(h&4)i++;
            check(!(h&0x81)&&i<=data.length);
            if(!(h&2)){
                const length=[];
                for(let n=data.length-i;;n>>>=7){
                    length.push(n&127|(n>127?128:0));
                    if(n<=127)break;
                }
                data=insert(data,i,length);data[start]|=2;
            }
            let n=0;
            for(let shift=0;;shift+=7){
                check(i<data.length&&shift<56);
                const b=data[i++];
                n+=(b&127)*2**shift;
                if(b<128)break;
            }
            check(n<=data.length-i);i+=n;
            if(h>>3===1)sequence=true;
            if(!start&&h>>3===2)delimiter=i;
        }
        if(s.key&&!sequence&&this.extra){data=insert(data,delimiter,this.extra);sequence=true;}
        let info;
        if(sequence)try{info=VideoDecoder.probe(data);}catch(e){if(e.code!==4)throw e;}
        s.key=!!info;
        return {info,chunk:new EncodedVideoChunk({...s,type:s.key?"key":"delta",data})};
    }
}
class Cursor {
    constructor(file,at=0,end=file.size){this.file=file;this.at=at;this.end=end;}
    get left(){return this.end-this.at;}
    skip(n){check(n>=0&&n<=this.left);this.at+=n;return this;}
    take(n){const p=this.at;this.skip(n);return this.file.read(p,n);}
    async uint(n=4,little=false,signed=false){
        check(n>0&&n<=8);
        const data=await this.take(n);
        let x=signed&&data[little?n-1:0]>=128?-1:0;
        for(let i=0;i<n;i++)x=x*256+data[little?n-i-1:i];
        return integer(x);
    }
    async tag(n=4){return String.fromCharCode(...await this.take(n));}
    async vint(id=false){
        const b=await this.uint(1);
        check(b!==0);
        const n=Math.clz32(b)-24;
        let v=id?b:b&127>>n;
        if(n){
            const tail=await this.take(n);
            if(!id&&v===(127>>n)&&tail.every(x=>x===255))return Infinity;
            for(const b of tail)v=v*256+b;
        }
        return !id&&v===2**(7*(n+1))-1?Infinity:integer(v);
    }
    async *children(ebml=false){
        const p=new Cursor(this.file,this.at,this.end);
        while(p.left){
            const start=p.at;
            let size,id;
            if(ebml){
                id=await p.vint(true);size=await p.vint();
                if(size===Infinity)size=p.left;
            }else{
                size=await p.uint();id=await p.tag();
                if(size===1)size=await p.uint(8);
                size=size?size-(p.at-start):p.left;
            }
            const at=p.at;
            p.skip(size);
            const child=new Cursor(p.file,at,p.at);
            child.id=id;child.start=start;
            yield child;
            // An unknown-length WebM cluster ends at its next sibling.
            p.at=child.end;
        }
    }
    async find(id){
        for await(const c of this.children(typeof id==="number"))if(c.id===id)return c;
    }
    async field(id,fallback=0){const c=await this.find(id);return c?c.uint(c.left):fallback;}
}
async function ivf(f){
    const p=new Cursor(f,4);
    check(await p.uint(2,true)===0);
    const header=await p.uint(2,true);
    check(header>=32&&await p.tag()==="AV01");
    const rate=await p.skip(4).uint(4,true),step=await p.uint(4,true)*1000000;
    check(rate&&step);
    p.skip(header-p.at);
    while(p.left){
        const n=await p.uint(4,true),pts=scale(await p.uint(8,true),step,rate);
        check(n>=3);
        const b=await f.read(p.at,3),type=(b[0]===18&&!b[1]?b[2]:b[0])>>3;
        const last=f.samples.at(-1);
        if(last&&pts>last.timestamp)last.duration=pts-last.timestamp;
        f.add(p.at,n,pts,scale(1,step,rate),type!==3&&type!==6);p.skip(n);
    }
}
async function webm(f){
    const segment=await new Cursor(f).find(0x18538067);
    check(segment);
    let track,tick=1000000,duration;
    for await(const c of segment.children(true)){
        if(c.id===0x1549a966)tick=await c.field(0x2ad7b1,tick);
        if(c.id===0x1654ae6b)for await(const item of c.children(true)){
            if(item.id!==0xae)continue;
            const codec=await item.find(0x86),video=await item.find(0xe0);
            if(codec?.left!==5||await codec.tag(5)!=="V_AV1"||!video)continue;
            check(!await item.find(0x6d80),"Unsupported WebM content encoding");
            track=await item.field(0xd7);
            const ns=await item.field(0x23e383);
            duration=ns?Math.trunc(ns/1000):-1;
            const extra=await item.find(0x63a2);
            if(extra)await f.privateData(extra);
            const color=await video.find(0x55b0);
            if(color){
                const range=await color.field(0x55b9);
                if(range===1||range===2)f.colorSpace.fullRange=range===2;
                for(const [id,key] of [[0x55b1,"matrix"],[0x55ba,"transfer"],[0x55bb,"primaries"]]){
                    const v=await color.field(id,-1);
                    check(v<255);if(v>=0)f.colorSpace[key]=v;
                }
                check([0,8].includes(await color.field(0x55b2)));
            }
            break;
        }
        if(track&&c.id===0x1f43b675)break;
    }
    check(tick&&track);
    for await(const cluster of segment.children(true)){
        if(cluster.id!==0x1f43b675)continue;
        let base=0;
        for await(const c of cluster.children(true)){
            if(c.id===0x1f43b675||c.id===0x1c53bb6b){cluster.end=c.start;break;}
            if(c.id===0xe7){base=await c.uint(c.left);continue;}
            let block=c,key=true,d=duration;
            if(c.id===0xa0){
                block=await c.find(0xa1);key=!await c.find(0xfb);
                const len=await c.field(0x9b,-1);
                if(len>=0)d=scale(len,tick,1000);
            }else if(c.id!==0xa3)continue;
            if(!block||await block.vint()!==track)continue;
            const t=base+await block.uint(2,false,true),flags=await block.uint(1);
            check(!(flags&6),"Laced WebM video is unsupported");
            f.add(block.at,block.left,scale(t,tick,1000),d,c.id===0xa3?!!(flags&128):key);
        }
    }
}
// MP4 sample tables are consumed in lockstep. No mdat or complete moov
// needs to fit into a single transfer.
async function header(c){return c.skip((await c.uint())>>>24?16:8).uint();}
async function runs(c){
    if(!c)return ()=>0;
    const signed=(await c.uint())>>>24===1;
    let left=await c.uint(),n=0,value;
    return async()=>{
        if(!n){
            check(left-- > 0);n=await c.uint();check(n);
            value=await c.uint(4,false,signed);
        }
        n--;return value;
    };
}
async function samples(f,m,table){
    const sizes=await table.find("stsz");
    if(!sizes)return;
    const fixed=await sizes.skip(4).uint(),count=await sizes.uint();
    if(!count)return;
    check(count<=LIMIT);
    const wide=await table.find("co64"),offsets=wide||await table.find("stco");
    const chunks=await offsets.skip(4).uint(),sc=await table.find("stsc");
    let changes=await sc.skip(4).uint(),next=await sc.uint(),per;
    check(chunks<=count&&changes&&next===1);
    const duration=await runs(await table.find("stts")),composition=await runs(await table.find("ctts"));
    const sync=await table.find("stss");
    let keys=sync?await sync.skip(4).uint():0,key=keys?await sync.uint():0;
    for(let chunk=1;chunk<=chunks;chunk++){
        if(chunk===next){
            per=await sc.uint();
            check(per&&await sc.uint()===m.description);
            next=--changes?await sc.uint():Infinity;check(next>chunk);
        }
        let at=await offsets.uint(wide?8:4);
        check(per<=count-f.samples.length);
        for(let i=0;i<per;i++){
            const size=fixed||await sizes.uint(),isKey=!sync||f.samples.length+1===key;
            m.add(at,size,await duration(),await composition(),isKey);
            if(sync&&isKey&&--keys)key=await sync.uint();
            at+=size;
        }
    }
    check(f.samples.length===count);
}
async function fragment(f,m,traf,moof,end){
    const head=await traf.find("tfhd"),flags=await head.uint();
    if(await head.uint()!==m.track)return Infinity;
    const base=flags&1?await head.uint(8):flags&0x20000?moof:end;
    check(base<=f.size&&(!(flags&2)||await head.uint()===m.description));
    const duration=flags&8?await head.uint():m.duration,size=flags&16?await head.uint():m.size;
    const defaults=flags&32?await head.uint():m.flags;
    const decode=await traf.find("tfdt");
    if(decode)m.time=await decode.uint((await decode.uint())>>>24?8:4);
    let at=base;
    for await(const run of traf.children()){
        if(run.id!=="trun")continue;
        const flags=await run.uint(),count=await run.uint();
        check(count<=LIMIT-f.samples.length);
        if(flags&1)at=base+await run.uint(4,false,true);
        const first=flags&4?await run.uint():defaults;
        for(let i=0;i<count;i++){
            const d=flags&256?await run.uint():duration,s=flags&512?await run.uint():size;
            const bits=flags&1024?await run.uint():i?defaults:first;
            const offset=flags&2048?await run.uint(4,false,flags>>>24):0;
            m.add(at,s,d,offset,!(bits&65536));at+=s;
        }
    }
    return at;
}
async function mp4(f){
    const file=new Cursor(f),movie=await file.find("moov");
    check(movie);
    const m={time:0,shift:0,flags:0,duration:0,size:0,
        add(at,n,d,offset,key){
            f.add(at,n,scale(this.time+offset,1000000,this.rate)+this.shift,
                d?scale(d,1000000,this.rate):-1,key);
            this.time=integer(this.time+d);
        }
    };
    for await(const track of movie.children()){
        if(track.id!=="trak")continue;
        const media=await track.find("mdia"),minf=await media?.find("minf");
        const table=await minf?.find("stbl"),entries=await table?.find("stsd");
        if(!entries)continue;
        m.description=0;
        const count=await entries.skip(4).uint();
        for await(const sample of entries.children()){
            check(++m.description<=count);
            if(sample.id!=="av01")continue;
            await f.privateData(await sample.skip(78).find("av1C"));
            const color=await sample.find("colr");
            if(color&&await color.tag()==="nclx"){
                const primaries=await color.uint(2),transfer=await color.uint(2),matrix=await color.uint(2);
                check(primaries<256&&transfer<256&&matrix<255);
                f.colorSpace={primaries,transfer,matrix,fullRange:!!(await color.uint(1)&128)};
            }
            m.track=await header(await track.find("tkhd"));m.rate=await header(await media.find("mdhd"));
            check(m.track&&m.rate);
            const edit=await (await track.find("edts"))?.find("elst");
            if(edit){
                const width=(await edit.uint())>>>24?8:4,total=await edit.uint();
                check(total<=2);
                for(let i=0;i<total;i++){
                    const length=await edit.uint(width),start=await edit.uint(width,false,true);
                    check(await edit.uint()===65536&&start>=-1&&(start===-1)===(i+1<total));
                    if(start===-1)m.shift=scale(length,1000000,await header(await movie.find("mvhd")));
                    else m.shift-=scale(start,1000000,m.rate);
                }
            }
            await samples(f,m,table);
            break;
        }
        if(m.track)break;
    }
    check(m.track);
    const ext=await movie.find("mvex");
    if(ext)for await(const c of ext.children()){
        if(c.id!=="trex"||await c.skip(4).uint()!==m.track)continue;
        m.duration=await c.skip(4).uint();m.size=await c.uint();m.flags=await c.uint();
    }
    for await(const moof of file.children()){
        if(moof.id!=="moof")continue;
        let end=moof.start;
        for await(const traf of moof.children())if(traf.id==="traf")end=await fragment(f,m,traf,moof.start,end);
    }
}
export class AV1Reader {
    #file;#busy=false;#next=0;
    static async open(path){
        const reader=new AV1Reader(),f=new File(String(path),await Zeus.fetchByteLength(path));
        const magic=await new Cursor(f).uint();
        await (magic===0x444b4946?ivf:magic===0x1a45dfa3?webm:mp4)(f);
        check(f.samples.length);
        const {info}=await f.packet(f.samples[0]);
        check(info,"Missing AV1 keyframe");
        reader.config=Object.freeze({...info,colorSpace:Object.freeze(f.colorSpace)});
        check((await VideoDecoder.isConfigSupported(reader.config)).supported,"Unsupported AV1 configuration");
        reader.#file=f;
        return reader;
    }
    get length(){return this.#file?.samples.length??0;}
    async #use(fn){
        check(this.#file&&!this.#busy,"Closed or busy AV1 reader");
        this.#busy=true;
        try{return await fn(this.#file);}finally{this.#busy=false;}
    }
    read(){
        return this.#use(async f=>{
            if(this.#next===f.samples.length)return null;
            const {chunk}=await f.packet(f.samples[this.#next]);
            this.#next++;return chunk;
        });
    }
    seek(timeUs){
        return this.#use(async f=>{
            integer(timeUs);
            for(let i=f.samples.length-1;i>=0;i--){
                const sample=f.samples[i];
                if(!sample.key||(i&&sample.timestamp>timeUs))continue;
                if((await f.packet(sample)).info){this.#next=i;return sample.timestamp;}
            }
            throw Error("No sync sample");
        });
    }
    close(){this.#file=null;}
    async *[Symbol.asyncIterator](){
        for(let chunk;(chunk=await this.read());)yield chunk;
    }
}

// A small queue of owned WebCodecs frames. The render clock advances only
// when samples reach the graph. A silent film uses the monotonic game clock.
export class MoviePlayer {
    static async open(path,context,{audioTrack=0,subtitleTrack=-1}={}){
        const raw=await Zeus.movieTracks(path);
        const view=new DataView(raw.buffer,raw.byteOffset,raw.byteLength);
        let at=0;
        const word=()=>{at+=4;return view.getUint32(at-4,true);};
        const time=()=>{at+=8;return Number(view.getBigUint64(at-8,true));};
        const text=()=>{const n=word();at+=n;return new TextDecoder().decode(raw.subarray(at-n,at));};
        const sounds=word(),texts=word();
        const m=new MoviePlayer();
        m.audioTracks=Array.from({length:sounds},text);
        m.subtitleTracks=Array.from({length:texts},()=>({language:text(),cues:Array.from({length:word()},()=>({start:time(),end:time(),text:text()}))}));
        m.subtitleTrack=subtitleTrack;
        m.path=path;m.context=context;m.frames=[];m.elapsed=0;m.serial=0;m.loop=false;
        try{
            m.reader=await AV1Reader.open(path);
            m.decoder=new VideoDecoder({output:f=>{if(m.closed)f.close();else m.frames.push(f);},error:e=>m.error=e});
            m.decoder.configure(m.reader.config);
            if(sounds)await m.selectAudio(audioTrack);
            m.fill();
            return m;
        }catch(e){m.close();throw e;}
    }
    get position(){return this.audio&&!this.silentTail?this.audio.position:this.elapsed+(this.since==null?0:(performance.now()-this.since)/1000);}
    get duration(){return Math.max(this.audio?.duration??0,this.videoDuration??0);}
    get subtitle(){
        const t=this.position*1e6;
        return this.subtitleTracks[this.subtitleTrack]?.cues.find(c=>c.start<=t&&t<c.end)?.text??"";
    }
    async selectAudio(track){
        const sound=await this.context.openStream(this.path,{track});
        if(this.closed){sound.release();return;}
        const time=this.position;
        try{if(time)sound.seek(time);sound.connect(this.context.destination);}
        catch(e){sound.release();throw e;}
        this.audio?.release();this.audio=sound;this.audioTrack=track;this.silentTail=false;this.since=null;
        if(this.playing&&!this.buffering)sound.play();
    }
    play(){this.playing=true;if(this.frames.length||this.started)this.startClock();else this.buffering=true;}
    startClock(){
        this.buffering=false;this.started=true;
        if(this.audio&&!this.silentTail)this.audio.play();else this.since??=performance.now();
    }
    pause(){this.elapsed=this.position;this.since=null;this.playing=false;this.audio?.pause();}
    async seek(seconds){
        if(!Number.isFinite(seconds)||seconds<0||seconds>86400||(this.audio?.duration>0&&seconds>this.audio.duration))throw RangeError("Invalid time");
        if(this.seeking)throw Error("Seek pending");
        this.seeking=true;
        try{
            this.serial++;this.buffering=true;this.started=false;this.silentTail=false;
            this.audio?.pause();this.since=null;
            this.decoder.reset();
            await this.reading;
            if(this.closed)return;
            for(const f of this.frames.splice(0))f.close();
            await this.reader.seek(Math.round(seconds*1e6));
            if(this.closed)return;
            this.decoder.configure(this.reader.config);this.eof=false;this.flushed=false;this.elapsed=seconds;
            this.audio?.seek(seconds);
        }finally{this.seeking=false;}
        this.fill();
    }
    fill(){
        if(this.closed||this.reading||this.seeking||this.eof||this.error)return;
        const token=this.serial;
        this.reading=(async()=>{
            while(!this.closed&&token===this.serial&&this.frames.length+this.decoder.decodeQueueSize<6){
                const chunk=await this.reader.read();
                if(this.closed||token!==this.serial)return;
                if(!chunk){
                    this.eof=true;
                    await this.decoder.flush();
                    if(token===this.serial)this.flushed=true;
                    return;
                }
                this.videoDuration=(chunk.timestamp+(chunk.duration??0))/1e6;
                this.decoder.decode(chunk);
            }
        })().catch(e=>{if(token===this.serial)this.error=e;}).finally(()=>{this.reading=null;});
    }
    // Call once per animation frame. The caller owns any returned frame.
    update(){
        if(this.error)throw this.error;
        if(this.audio?.state==="error")throw Error("Audio decode failed");
        if(this.closed||this.seeking)return null;
        this.fill();
        if(this.playing&&this.buffering&&this.frames.length)this.startClock();
        let result=null;
        // Alternate language tracks may finish before the last video frame.
        if(!this.silentTail&&this.audio?.state==="ended"){
            this.elapsed=this.audio.position;
            this.since=this.playing?performance.now():null;
            this.silentTail=true;
        }
        const time=this.position*1e6;
        while(this.frames.length&&this.frames[0].timestamp<=time+1000){
            result?.close();result=this.frames.shift();
        }
        if(this.ended&&this.loop&&this.playing)this.seek(0).catch(e=>this.error=e);
        return result;
    }
    get ended(){return !this.seeking&&!!this.flushed&&!this.frames.length&&(!this.audio||this.audio.state==="ended");}
    close(){
        if(this.closed)return;
        this.closed=true;this.serial++;this.audio?.release();
        if(this.decoder&&this.decoder.state!=="closed")this.decoder.close();
        for(const f of this.frames.splice(0))f.close();
        this.reader?.close();
    }
}
