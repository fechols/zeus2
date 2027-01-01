import {MoviePlayer} from "zeus:av1";
async function test() {
    const info = Zeus.gpuMemory();
    if (typeof info.budget !== "bigint" || info.available > info.budget || info.used < 0n)
        throw Error("GPU budget");
    const context = new AudioContext();
    for (const path of ["tone.flac", "tone.ogg", "tone.opus"]) {
        const stream = await context.openStream(path);
        const gain = context.createGain();
        stream.connect(gain).connect(context.destination);
        stream.loop = true;
        stream.play();
        stream.pause();
        stream.seek(0.25);
        if (stream.position !== 0.25 || stream.state !== "paused") throw Error(path);
        stream.release();
        gain.release();
    }
    // Full queues must park, release must return a slot and a sleeping
    // decoder must wake for a seek, a loop and a restart after EOF.
    const slots = [];
    for (let i = 0; i < 16; ++i) slots.push(await context.openStream("tone.flac"));
    let refused = false;
    try { await context.openStream("tone.flac"); } catch { refused = true; }
    if (!refused) throw Error("stream limit");
    slots.pop().release();
    const probe = await context.openStream("tone.ogg");
    for (const s of slots) s.release();
    const mute = context.createGain();
    mute.gain.value = 0;
    probe.connect(mute).connect(context.destination);
    probe.loop = true;
    probe.seek(0.25);
    probe.play();
    while (probe.position >= 0.25) await new Promise(requestAnimationFrame);
    probe.loop = false;
    await probe.ended();
    probe.play();
    if (probe.state !== "playing") throw Error("restart");
    await probe.ended();
    if (probe.position < 0.4) throw Error("incomplete stream");
    probe.release();
    mute.release();
    const movie = await MoviePlayer.open("movie.mkv", context, {audioTrack:1,subtitleTrack:0});
    if (movie.audioTracks.join() !== "en,es" || movie.subtitleTracks.length !== 1) throw Error("tracks");
    let cue = false, frames = 0;
    await movie.selectAudio(0);
    await movie.selectAudio(1);
    await movie.seek(0);
    movie.play();
    function update() {
        const frame = movie.update();
        if (frame) { ++frames; frame.close(); }
        cue ||= movie.subtitle === "Zeus";
        if (!movie.ended) return requestAnimationFrame(update);
        if (!frames || !cue || movie.position < 0.9) throw Error("movie timing");
        console.log("movie passed", frames);
        movie.close();
        Zeus.exit();
    }
    requestAnimationFrame(update);
}
test().catch(e => { console.error(e.stack); Zeus.exit(); });
