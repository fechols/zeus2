// JS borrows no user pointers. The bus reads and writes dedicated regions
// above the device scratch area, held until completion or cancellation.
if(turbo){
    const rank=native.rank(),size=native.ranks();
    const pending=new Set(),requests=reservations;
    const errors=["","AGAIN","INVALID","SIZE","CLOSED","LIMIT","FAULT"];
    function check(rc,status){
        if(rc<0)throw Object.assign(new Error("Turbo "+errors[-rc]),{code:errors[-rc],status});
        return rc;
    }
    function word(x){
        if(x!==(x>>>0))throw new RangeError("Expected an unsigned 32-bit integer");
        return x;
    }
    function peer(i){
        if(word(i)>=size||i===rank)throw new RangeError("Invalid Turbo peer");
        return i;
    }
    function buffer(b){
        if(!ArrayBuffer.isView(b))throw new TypeError("Expected a typed array");
        return raw(b);
    }
    function allocate(length){
        length=word(length);
        const address=freeAddress(Math.max(16<<20,next),length);
        growTo(address+length);
        return {address,length};
    }
    function bus(op,other,tag,region={address:0,length:0}){
        return temporary(()=>{
            const status=alloc(12);
            const result=native.turbo(op,other,word(tag),region.address,region.length,status);
            return [result,{peer:u32(status),port:u32(status+4),size:u32(status+8)}];
        });
    }
    const nextTurn=()=>new Promise(resolve=>pending.add(resolve));
    pumps.push(()=>{const ready=[...pending];pending.clear();for(const f of ready)f();});
    function post(op,other,tag,data){
        peer(other);word(tag);
        const send=op===1||op===4;
        const region=allocate(send?buffer(data).length:typeof data==="number"?data:buffer(data).length);
        if(send)new Uint8Array(memory.buffer,region.address,region.length).set(buffer(data));
        const [rc,status]=bus(op,other,tag,region);
        if(rc===-1)return null;
        check(rc,status);
        const r={...region,send,into:!send&&typeof data!=="number"?data:null};
        if(op===1)return true;
        if(op===2)return result(r,status);
        const request=Object.freeze({id:rc});
        requests.set(request,r);
        return request;
    }
    function result(r,status){
        if(r.send)return status;
        const data=new Uint8Array(memory.buffer,r.address,status.size).slice();
        if(r.into)buffer(r.into).set(data);
        return data;
    }
    function probe(other,tag){
        const [rc,status]=bus(3,peer(other),tag);
        if(rc===-1)return null;
        check(rc,status);
        return status;
    }
    function tryRecv(other,tag,into){
        if(into===undefined){
            const status=probe(other,tag);
            if(!status)return null;
            into=status.size;
        }
        return post(2,other,tag,into);
    }
    function test(req){
        const r=requests.get(req);
        if(!r)throw new TypeError("Invalid or completed Turbo request");
        const [rc,status]=bus(6,req.id,0);
        if(rc===-1)return null;
        requests.delete(req);
        check(rc,status);
        return result(r,status);
    }
    function cancel(req){
        if(!requests.has(req))throw new TypeError("Invalid or completed Turbo request");
        const [rc]=bus(11,req.id,0);
        if(rc===-1)return false;
        check(rc);
        requests.delete(req);
        return true;
    }
    async function retry(fn){
        for(;;){const v=fn();if(v!==null)return v;await nextTurn();}
    }
    const wait=req=>retry(()=>test(req));
    async function waitAny(list){
        if(!list.length)throw new RangeError("Empty request list");
        return retry(()=>{
            for(const [index,req] of list.entries()){
                const value=test(req);
                if(value!==null)return {index,value};
            }
            return null;
        });
    }
    async function waitAll(list){
        const results=await Promise.allSettled(list.map(wait));
        const error=results.find(r=>r.status==="rejected");
        if(error)throw error.reason;
        return results.map(r=>r.value);
    }
    async function send(other,tag,data){
        const copy=buffer(data).slice();
        if(copy.length<=4096){await retry(()=>post(1,other,tag,copy));return;}
        await wait(await retry(()=>post(4,other,tag,copy)));
    }
    const recv=(other,tag,into)=>retry(()=>tryRecv(other,tag,into));
    async function sendrecv(to,outPort,data,from,inPort,into){
        peer(to);peer(from);word(outPort);word(inPort);
        const [,incoming]=await Promise.all([send(to,outPort,data),recv(from,inPort,into)]);
        return incoming;
    }
    let inBarrier=false;
    async function barrier(){
        if(inBarrier)throw new Error("Turbo barrier already pending");
        inBarrier=true;
        try{
            for(;;){
                const [rc]=bus(9,0,0);
                if(rc!==-1){check(rc);return;}
                await nextTurn();
            }
        }finally{inBarrier=false;}
    }
    function peers(root,tag){
        if(word(root)>=size)throw new RangeError("Invalid root");
        word(tag);
        return Array.from({length:size},(_,i)=>i).filter(i=>i!==root);
    }
    async function broadcast(root,tag,data){
        const others=peers(root,tag);
        if(rank!==root)return recv(root,tag);
        const copy=buffer(data).slice();
        await Promise.all(others.map(i=>send(i,tag,copy)));
        return copy;
    }
    async function scatter(root,tag,data){
        const others=peers(root,tag);
        if(rank!==root)return recv(root,tag);
        const all=buffer(data),n=all.length/size;
        if(!Number.isInteger(n))throw new RangeError("Uneven scatter");
        const part=i=>all.slice(i*n,(i+1)*n);
        const mine=part(root);
        await Promise.all(others.map(i=>send(i,tag,part(i))));
        return mine;
    }
    async function gather(root,tag,data){
        const others=peers(root,tag);
        if(rank!==root)return send(root,tag,data);
        const local=buffer(data),n=local.length,out=new Uint8Array(size*n);
        out.set(local,root*n);
        for(const i of others){
            const b=await recv(i,tag);
            if(b.length!==n)throw new RangeError("Uneven gather");
            out.set(b,i*n);
        }
        return out;
    }
    async function reduce(root,tag,data,combine){
        const others=peers(root,tag);
        if(rank!==root)return send(root,tag,data);
        const out=buffer(data).slice();
        for(const i of others){
            const b=await recv(i,tag);
            if(b.length!==out.length)throw new RangeError("Uneven reduction");
            combine(out,b,i);
        }
        return out;
    }
    zeus.mpi=Object.freeze({rank,size,setFrameRank:id=>native.frame_rank(id),trySend:(p,t,d)=>!!post(1,p,t,d),tryRecv,probe,send,recv,sendrecv,
        isend:(p,t,d)=>post(4,p,t,d),irecv:(p,t,d)=>post(5,p,t,d),test,wait,waitAny,waitAll,cancel,
        barrier,broadcast,scatter,gather,reduce,
        finalize(){if(requests.size||pending.size||inBarrier)throw new Error("Unfinished Turbo operations");retired=true;}
    });
}
