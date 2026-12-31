let state,slot;
function checksum(seed){
    let x=seed|0;
    for(let i=0;i<1048576;i++)x=(Math.imul(x,1664525)+1013904223)^(x>>>13);
    return x;
}
globalThis.onmessage=({data})=>{
    if(data){
        state=data.state;slot=data.id+1;
        Atomics.store(state,slot,data.id);
        postMessage("ready");return;
    }
    Atomics.store(state,slot,checksum(Atomics.load(state,slot)));
    Atomics.sub(state,0,1);
};
