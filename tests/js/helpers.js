let ok=false;
const data=await (await fetch("a.wasm")).arrayBuffer();
try {await WebAssembly.compile(data)}catch(e){console.log("blocked", e.message);ok=true;}
if(!ok)throw Error("dynamic compile");
try { await Zeus.wasm("missing.wasm"); throw Error("undeclared helper accepted"); }
catch(e){ if(!String(e).includes("undeclared Wasm helper")) throw e; }
await Zeus.wasm("b.wasm");
await WebAssembly.instantiateStreaming(fetch("a.wasm"));
await Zeus.saves.write("test","hello");
if(new TextDecoder().decode(await Zeus.saves.read("test"))!=="hello")throw Error("save");
console.log("Wasm helpers + saves OK");
Zeus.exit();
