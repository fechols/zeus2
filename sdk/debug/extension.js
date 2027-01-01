"use strict";
const vscode = require("vscode");
const {spawn} = require("node:child_process");

async function launch(config,port,log,children) {
    const args=[config.cartridge,"--dap",String(port),"--dap-wait",...(config.args??[])];
    if(config.symbols)args.push("--debug-module",config.symbols);
    const player=spawn(config.player??"zeus2",args,{windowsHide:true,stdio:["ignore","pipe","pipe"]});
    children.add(player);
    player.stdout.on("data",buf=>log.append(buf.toString()));
    await new Promise((resolve,reject)=>{
        const timer=setTimeout(()=>{player.kill();reject(Error("Zeus did not start listening"));},30000);
        let text="";
        function finish(error){clearTimeout(timer);if(error)reject(error);else resolve();}
        player.once("error",finish);
        player.once("exit",code=>{children.delete(player);finish(Error("Zeus exited ("+code+"). See the Zeus 2 output."));});
        player.stderr.on("data",buf=>{
            log.append(buf.toString());
            text=(text+buf).slice(-2048);
            if(text.includes("listening on 127.0.0.1:"+port))finish();
        });
    });
}
function memoryPage(data,address){
    const lines=[];
    for(let i=0;i<data.length;i+=16){
        const row=data.subarray(i,i+16);
        const hex=Array.from(row,n=>n.toString(16).padStart(2,"0")).join(" ");
        const ascii=Array.from(row,n=>n>=32&&n<=126?String.fromCharCode(n):".").join("");
        lines.push("0x"+(address+BigInt(i)).toString(16).padStart(16,"0")+"  "+hex.padEnd(47)+"  "+ascii);
    }
    return lines.join("\n");
}
function active(){
    const s=vscode.debug.activeDebugSession;
    if(s?.type!=="zeus2")throw Error("Start a Zeus 2 debug session and pause the cartridge first.");
    return s;
}
const pages=new Map();
const changed=new vscode.EventEmitter();
async function inspect(){
    const session=active();
    const input=await vscode.window.showInputBox({prompt:"Address, optionally prefixed by thread number",value:"1:0x100000000",
        validateInput:s=>/^(?:[1-9]\d*:)?(?:0x[0-9a-f]+|\d+)$/i.test(s)?null:"Use an integer or hex address"});
    if(!input)return;
    const [value,thread]=input.split(":").reverse();
    let address=BigInt(value);
    for(;;){
        const ref=(thread?thread+":":"")+"0x"+address.toString(16);
        const page=await session.customRequest("readMemory",{memoryReference:ref,count:256});
        const data=Buffer.from(page.data??"","base64");
        const content=memoryPage(data,address)||"Outside committed memory";
        const uri=vscode.Uri.parse("zeus2-memory:/Thread-"+(thread??"current")+".hex");
        pages.set(uri.toString(),content);
        changed.fire(uri);
        await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(uri),{preview:true,viewColumn:vscode.ViewColumn.Beside});
        const action=await vscode.window.showQuickPick(["Next 256 bytes","Previous 256 bytes","Refresh","Done"],{title:ref});
        if(!action||action==="Done")return;
        if(action.startsWith("Next"))address+=256n;
        if(action.startsWith("Previous"))address=address>=256n?address-256n:0n;
    }
}
async function watch(){
    const session=active();
    const value=await vscode.window.showInputBox({prompt:"Watch writes to a byte at this address. Leave empty to clear.",value:"0x100000000"});
    if(value===undefined)return;
    const result=await session.customRequest("setDataBreakpoints",{breakpoints:value?[{dataId:"0x"+BigInt(value).toString(16),accessType:"write"}]:[]});
    if(value&&!result.breakpoints[0].verified)throw Error("Address is outside committed memory.");
}
exports.activate=context=>{
    const log=vscode.window.createOutputChannel("Zeus 2"),children=new Set();
    context.subscriptions.push(log,changed,
        vscode.workspace.registerTextDocumentContentProvider("zeus2-memory",{
            onDidChange:changed.event,provideTextDocumentContent:uri=>pages.get(uri.toString())??""
        }),{dispose(){for(const p of children)p.kill();}},
        vscode.debug.registerDebugAdapterDescriptorFactory("zeus2",{
            async createDebugAdapterDescriptor(session){
                const config=session.configuration,port=config.port??4711;
                if(!Number.isInteger(port)||port<1||port>65535)throw Error("Invalid Zeus debug port");
                if(config.request==="launch")await launch(config,port,log,children);
                return new vscode.DebugAdapterServer(port,"127.0.0.1");
            }
        }),
        vscode.commands.registerCommand("zeus2.memory",inspect),
        vscode.commands.registerCommand("zeus2.watch",watch));
    return {memoryPage};
};
