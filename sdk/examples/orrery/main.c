/* Three interlocking orbits. Animate only the three parent transforms. */
#include <web.h>
#include <zeus_three.h>
#include <math.h>

static ZeusThreeRenderer renderer;
static ZeusThreeProperties scene, camera, rings[3];
static ZeusThreeProperties add(ZeusThree parent, ZeusThree node, uint32_t color) {
    ZeusThreeProperties p = {0};
    zeusThreeGet(node, &p);
    p.color = color;
    if (parent)
        zeusThreeAdd(parent, node);
    return p;
}
static void apply(ZeusThreeProperties p) {
    zeusThreeUpdate(&p, 1);
    zeusThreeRelease(p.id);
}
static void frame(double ms) {
    for (int i = 0; i < 3; i++)
        rings[i].rotation[1] = ms * 0.0005f * (i + 1) + i;
    if (!zeusThreeUpdate(rings, 3) || !zeusThreeRender(renderer, scene.id, camera.id, NULL, false)) {
        consoleLog("Orrery render failed");
        windowClose();
        return;
    }
    requestAnimationFrame(frame);
}
static void ready(WebPromise p, void *user) {
    renderer = webPromiseTakeThreeRenderer(p);
    if (!renderer) {
        webReady(1);
        return;
    }
    scene = add(0, zeusThreeCreate(ZEUS_THREE_SCENE), 0x0b1126);
    scene.flags |= ZEUS_THREE_SHADOWS;
    camera = add(0, zeusThreeCreate(ZEUS_THREE_PERSPECTIVE), 0);
    camera.params[0] = 43;
    camera.params[1] = (float)windowInnerWidth() / windowInnerHeight();
    camera.params[2] = 0.1f;
    camera.params[3] = 80;
    camera.position[1] = 2.5f;
    camera.position[2] = 7;
    camera.rotation[0] = -atanf(2.5f / 7);
    zeusThreeUpdate(&scene, 1);
    zeusThreeUpdate(&camera, 1);
    ZeusThreeProperties sun = add(scene.id, zeusThreeCreate(ZEUS_THREE_DIRECTIONAL), 0xffecda);
    sun.flags |= ZEUS_THREE_CAST;
    sun.position[0] = 4;
    sun.position[1] = 7;
    sun.position[2] = 3;
    sun.params[0] = 3.1f;
    sun.params[5] = 6;
    sun.params[6] = 1024;
    apply(sun);
    ZeusThreeProperties fill = add(scene.id, zeusThreeCreate(ZEUS_THREE_HEMISPHERE), 0xbcdfff);
    fill.secondary = 0x795492;
    fill.position[1] = 1;
    fill.params[0] = 1.7f;
    apply(fill);
    ZeusThreeProperties base = add(scene.id, zeusThreePrimitive(ZEUS_THREE_CYLINDER, 3.8f, 4, 0.32f, 96, 1), 0x354372);
    base.flags |= ZEUS_THREE_RECEIVE;
    base.position[1] = -1.97f;
    apply(base);
    ZeusThreeProperties star = add(scene.id, zeusThreePrimitive(ZEUS_THREE_SPHERE, .67f, 48, 32, 0, 0), 0xff912f);
    star.secondary = 0x873604;
    star.params[2] = .45f;
    star.flags |= ZEUS_THREE_CAST;
    apply(star);
    uint32_t colors[] = {0x7aefff, 0xff6498, 0xffd284};
    for (int i = 0; i < 3; i++) {
        float radius = 1.02f + .28f * i;
        rings[i] = add(scene.id, zeusThreePrimitive(ZEUS_THREE_TORUS, radius, .033f, 12, 96, 6.2831853f), colors[i]);
        rings[i].flags |= ZEUS_THREE_CAST;
        rings[i].rotation[0] = .65f + .4f * i;
        rings[i].secondary = colors[i] & 0x313131;
        ZeusThreeProperties moon =
            add(rings[i].id, zeusThreePrimitive(ZEUS_THREE_SPHERE, .16f, 32, 16, 0, 0), colors[i]);
        moon.position[0] = radius;
        moon.params[2] = .25f;
        moon.flags |= ZEUS_THREE_CAST;
        apply(moon);
    }
    consoleLog("Orrery for C running");
    webReady(0);
}
void webStartup(void) {
    WebPromise p = zeusThreeInit();
    if (!webPromiseThen(p, ready, NULL))
        webReady(1);
    webPromiseRelease(p);
}
int main(void) {
    requestAnimationFrame(frame);
    return 0;
}
