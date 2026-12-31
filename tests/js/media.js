const codec = "av01.0.04M.08";
const decoded = [];
const decoder = new VideoDecoder({
    output(frame) {
        const options = {format:"RGBA"};
        const data = new Uint8Array(frame.allocationSize(options));
        decoded.push(frame.copyTo(data,options).then(() => {
            if (!data.some(x => x)) throw Error("Empty frame");
            frame.close();
        }));
    },
    error(e) { throw e; }
});
if (!(await VideoDecoder.isConfigSupported({codec})).supported) throw Error("AV1 disabled");
decoder.configure({codec});
const data = await (await fetch("video.obu")).arrayBuffer();
decoder.decode(new EncodedVideoChunk({type:"key",timestamp:0,data}));
await decoder.flush();
await Promise.all(decoded);
if (!decoded.length) throw Error("No video frame");
decoder.close();
const ctx = new AudioContext();
const buffer = await ctx.decodeAudioData(await (await fetch("tone.opus")).arrayBuffer());
if (!buffer.getChannelData(0).some(x => x)) throw Error("Empty audio");
const source = ctx.createBufferSource();
source.buffer = buffer;
source.connect(ctx.destination);
source.start();
await ctx.resume();
await source.ended();
console.log("JS media OK");
Zeus.exit();
