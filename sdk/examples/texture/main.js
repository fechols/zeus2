import {display} from "./quad.js";
const screen=await Zeus.startup(()=>display(device=>Zeus.texture.load(device,"picture.ktx2")));
function frame(){screen.draw();requestAnimationFrame(frame);}
requestAnimationFrame(frame);
