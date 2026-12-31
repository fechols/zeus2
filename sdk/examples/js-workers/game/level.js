class Level extends AudioWorkletProcessor {
    constructor(options) {
        super();
        this.samples = options.processorOptions.samples;
        this.started = false;
    }
    process(inputs, outputs) {
        const level = Atomics.load(this.samples, 0) / 100;
        for (const channel of outputs[0]) {
            for (let i = 0; i < channel.length; ++i)
                channel[i] = Math.sin((currentFrame+i) * 440 * 2 * Math.PI / sampleRate) * level;
        }
        if (!this.started) {
            this.port.postMessage(sampleRate);
            this.started = true;
        }
        return true;
    }
}
registerProcessor("level", Level);
