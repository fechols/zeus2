registerProcessor("tone",class extends AudioWorkletProcessor {
    process(inputs,outputs){
        const [left,right]=outputs[0];
        for(let i=0;i<left.length;i++)left[i]=right[i]=.1*Math.sin((currentFrame+i)*660*2*Math.PI/sampleRate);
        return true;
    }
});
