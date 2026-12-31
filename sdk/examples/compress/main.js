const text="A cartridge can keep playing while bytes are compressed.";
const bytes=new Zeus.Buffer(new TextEncoder().encode(text));
for(const format of ["deflate","deflate-raw","gzip","zstd"]){
    const compressed=await Zeus.compress(format,bytes);
    const result=await Zeus.decompress(format,compressed);
    if(new TextDecoder().decode(result)!==text)throw Error(format);
    console.log(format,compressed.length);
}
bytes.release();
Zeus.exit();
