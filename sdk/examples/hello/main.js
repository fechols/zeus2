await Zeus.startup(async()=>{
    const [font]=await queryLocalFonts();
    const bytes=await font.blob();
    const layout=await navigator.keyboard.getLayoutMap();
    console.log(font.family,bytes.size,layout.get("KeyQ"),await Zeus.fetchByteLength("manifest.json"));
    console.log("storage used",(await navigator.storage.estimate()).usage);
});
console.log("Hello from JavaScript",navigator.language,innerWidth,innerHeight);
for(let i=1;i<=3;i++)console.log("frame",i,await Zeus.nextAnimationFrame());
Zeus.exit();
