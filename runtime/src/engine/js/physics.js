// Calls share the trusted bootstrap scratch allocator. Only copied samples
// and opaque IDs reach game code, never a view into a live transfer.
if (!isDSP) {
function physicsVector(at){return new Float32Array(bytes.buffer,at,4).slice();}
const watchers=new Set();
pumps.push(()=>{for(const refresh of watchers)refresh();});
function checkedCount(n,max) {
    if(!Number.isSafeInteger(n)||n<0||n>max)throw new RangeError("Invalid physics count");
    return n;
}
class World {
    #refresh;
    onFrame(fn) {
        watchers.delete(this.#refresh);
        if(fn)watchers.add(this.#refresh=fn);
    }
    #device;
    #id;
    get id(){return this.#id;}
    constructor(dimension,restore) {
        if(![2,3].includes(dimension))throw new RangeError("Choose 2D or 3D");
        this.#device=dimension===2?native.rapier2d_call:native.rapier3d_call;
        Object.defineProperty(this,"dimension",{value:dimension});
        this.#id=restore===undefined?this.#call(physicsABI.call.NEW):this.#call(physicsABI.call.RESTORE,restore);
    }
    #call(op,...args){
        return temporary(()=>{
            const value=words(this.#device,op,args),status=Number(value>>32n);
            if(status)throw new Error("Rapier status "+status);
            return Number(value&0xffffffffn);
        });
    }
    async #wait(ticket){
        const poll=()=>{
            const state=this.#call(physicsABI.call.POLL,ticket);
            return state===physicsABI.status.PENDING ? undefined : state;
        };
        const state=poll()??await until(poll);
        if(state)throw new Error("Rapier batch status "+state);
    }
    async setContactHook(path){
        const key=path==null?0:temporary(()=>native.physics_module(...string(local(path))));
        if(path!=null&&!key)throw new TypeError("Unavailable or undeclared physicsWorklet "+path);
        const ticket=this.#call(physicsABI.call.HOOK,this.id,key,0,0);
        try {await this.#wait(ticket);}finally{this.#call(physicsABI.call.RELEASE,ticket);}
    }
    run(hz){
        if(!checkedCount(hz,1000))throw new RangeError("Expected 1 to 1000 Hz");
        return this.submit([{op:physicsABI.op.RUN,a:hz}]);
    }
    pause(){return this.submit([{op:physicsABI.op.PAUSE}]);}
    flush(){return this.step(0);}
    async snapshot(){
        const ticket=this.#call(physicsABI.call.CAPTURE,this.id);
        try{await this.#wait(ticket);}catch(error){this.#call(physicsABI.call.RELEASE,ticket);throw error;}
        let live=true;
        return {
            restore:()=>{
                if(!live)throw new Error("Released Rapier snapshot");
                return new World(this.dimension,ticket);
            },
            free:()=>{if(live)this.#call(physicsABI.call.RELEASE,ticket);live=false;}
        };
    }
    async submit(commands,steps=0,data=new Float32Array()){
        checkedCount(steps,240);
        const length=commands.length;
        const ticket=temporary(()=>{
            if(!Array.isArray(commands)||commands.length>4096||!(data instanceof Float32Array)||data.length>1048576)throw new TypeError("Invalid Rapier batch");
            const start=alloc(128*commands.length);
            commands.forEach((c,i)=>{
                const p=start+128*i;
                ["op","id","a","b","kind","flags","offset","len"].forEach((k,j)=>put(p+j*4,checkedCount(c[k]??0,0xffffffff)));
                ["p","q","v","w","params"].forEach((k,j)=>{
                    const f=c[k]??[];
                    for(let a=0;a<Math.min(j===4?8:4,f.length);a++)view.setFloat32(p+32+j*16+a*4,f[a]??0,true);
                });
            });
            return this.#call(physicsABI.call.SUBMIT,this.id,start,commands.length,copy(data),data.length,steps);
        });
        try{
            await this.#wait(ticket);
            return temporary(()=>{
                const p=alloc(length*80),count=this.#call(physicsABI.call.RESULTS,ticket,p,length);
                return Array.from({length:Math.min(count,length)},(_,i)=>{
                    const at=p+80*i;
                    return {status:u32(at),id:u32(at+4),a:u32(at+8),b:u32(at+12),
                        p:new Float32Array(bytes.buffer,at+16,4).slice(),q:new Float32Array(bytes.buffer,at+32,4).slice(),
                        v:new Float32Array(bytes.buffer,at+48,4).slice(),w:new Float32Array(bytes.buffer,at+64,4).slice()};
                });
            });
        }finally{this.#call(physicsABI.call.RELEASE,ticket);}
    }
    step(count=1){return this.submit([],count);}
    #stream(op,stride,room,key,record){
        return temporary(()=>{
            const frame=alloc(64),p=alloc(checkedCount(room,131072)*stride),count=this.#call(op,this.id,frame,p,room);
            return {tick:Number(u64(frame)),time:Number(u64(frame+8)),dropped:Number(u64(frame+16)),
                step:Number(u64(frame+24)),count:u32(frame+32),particles:u32(frame+36),lines:u32(frame+40),
                hz:u32(frame+44),queue:u32(frame+48),lostEvents:u32(frame+52),error:u32(frame+56),active:u32(frame+60),
                [key]:Array.from({length:count},(_,i)=>record(p+i*stride))};
        });
    }
    read(room=4096){
        return this.#stream(physicsABI.call.READ,104,room,"bodies",at=>({
            id:u32(at),flags:u32(at+4),previous:physicsVector(at+8),rotation0:physicsVector(at+24),
            position:physicsVector(at+40),rotation:physicsVector(at+56),
            velocity:physicsVector(at+72),angularVelocity:physicsVector(at+88)
        }));
    }
    events(room=8192){
        return temporary(()=>{
            const p=alloc(checkedCount(room,8192)*40),count=this.#call(physicsABI.call.EVENTS,this.id,p,room);
            return Array.from({length:count},(_,i)=>{
                const at=p+40*i;
                return {tick:Number(u64(at)),kind:u32(at+8),a:u32(at+12),b:u32(at+16),
                    flags:u32(at+20),value:physicsVector(at+24)};
            });
        });
    }
    lines(room=4096){
        return this.#stream(physicsABI.call.LINES,48,room,"segments",at=>({
            from:physicsVector(at),to:physicsVector(at+16),color:physicsVector(at+32)
        }));
    }
    particles(room=4096){
        return this.#stream(physicsABI.call.PARTICLES,24,room,"points",at=>({
            id:u32(at),index:u32(at+4),position:physicsVector(at+8)
        }));
    }
    close(){this.onFrame(null);if(this.id)this.#call(physicsABI.call.FREE,this.id);this.#id=0;}
}
zeus.physics=Object.freeze({World,...physicsABI});
}
