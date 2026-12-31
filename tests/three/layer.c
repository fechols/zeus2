#include <web.h>
#include <zeus_three.h>
#include <stdio.h>

static void report(float a, float b, float c, float d) {
    char text[128];
    snprintf(text, sizeof text, "sample %.8f %.8f %.8f %.8f", a, b, c, d);
    consoleLog(text);
}
static void sample(ZeusThree model) {
    float m[16] = {0};
    zeusThreeMatrixWorld(zeusThreeFind(model, "Claw"), m);
    report(m[0], m[1], m[12], m[13]);
}
static int pending = 5;
static void done(void) {
    if (--pending == 0)
        webReady(0);
}
static void watch(WebPromise request, WebCallback callback, WebError expected) {
    if (!webPromiseThen(request, callback, (void *)(uintptr_t)expected))
        webReady(1);
    webPromiseRelease(request);
}
static void checked(WebPromise p, void *expected) {
    if (webPromiseGetError(p) != (WebError)(uintptr_t)expected) {
        webReady(1);
        return;
    }
    if (!expected) {
        ZeusThree model = webPromiseTakeThreeModel(p);
        if (!model || zeusThreeClipCount(model) != 2) {
            webReady(1);
            return;
        }
        zeusThreeRelease(model);
    }
    done();
}
static void fetched(WebPromise p, void *expected) {
    WebBuffer b = webPromiseTakeBuffer(p);
    if (!b) {
        webReady(1);
        return;
    }
    watch(zeusThreeFromBufferAsync(b), checked, (WebError)(uintptr_t)expected);
    webBufferRelease(b);
}
static void loaded(WebPromise promise, void *user) {
    ZeusThree model = webPromiseTakeThreeModel(promise);
    if (!model || zeusThreeClipCount(model) != 2) {
        webReady(1);
        return;
    }
    ZeusThree mesh = zeusThreeFind(model, "Robot");
    if (zeusThreeKind(model) != ZEUS_THREE_GROUP || zeusThreeKind(mesh) != ZEUS_THREE_SKINNED_MESH ||
        zeusThreeBone(mesh, 3) != zeusThreeFind(model, "Claw")) {
        webReady(1);
        return;
    }
    float bounds[6];
    if (!zeusThreeBounds(model, bounds) || bounds[4] - bounds[1] < 3.949f || bounds[4] - bounds[1] > 3.951f) {
        webReady(1);
        return;
    }
    zeusThreeAnimate(model, ZEUS_THREE_PLAY, 0, 0, 0);
    zeusThreeAnimate(model, ZEUS_THREE_UPDATE, 0, 0, .25);
    sample(model);
    zeusThreeAnimate(model, ZEUS_THREE_PAUSE, 0, 0, 1);
    zeusThreeAnimate(model, ZEUS_THREE_UPDATE, 0, 0, .5);
    sample(model);
    zeusThreeAnimate(model, ZEUS_THREE_PAUSE, 0, 0, 0);
    zeusThreeAnimate(model, ZEUS_THREE_SET_TIME, 0, 0, 1);
    sample(model);
    zeusThreeAnimate(model, ZEUS_THREE_PLAY, 1, 0, 0);
    zeusThreeAnimate(model, ZEUS_THREE_CROSS_FADE, 1, 0, .5);
    zeusThreeAnimate(model, ZEUS_THREE_UPDATE, 0, 0, .25);
    sample(model);
    zeusThreeAnimate(model, ZEUS_THREE_STOP_ALL, 0, 0, 0);
    sample(model);
    ZeusThreeProperties claw;
    if (!zeusThreeGet(zeusThreeBone(mesh, 3), &claw)) {
        webReady(1);
        return;
    }
    claw.flags &= ~ZEUS_THREE_QUATERNION;
    claw.rotation[2] = .35f;
    claw.position[0] += .25f;
    zeusThreeUpdate(&claw, 1);
    sample(model);
    ZeusThreeProperties material;
    if (!zeusThreeGet(mesh, &material)) {
        webReady(1);
        return;
    }
    material.params[2] = .375f;
    if (!zeusThreeUpdate(&material, 1) || !zeusThreeRead(&mesh, 1, &material) || material.params[2] != .375f) {
        webReady(1);
        return;
    }
    zeusThreeRelease(model);
    done();
}
void webStartup(void) {
    ZeusThree a = zeusThreeCreate(ZEUS_THREE_GROUP), b = zeusThreeCreate(ZEUS_THREE_GROUP);
    ZeusThreeProperties p[2];
    zeusThreeGet(a, p);
    zeusThreeGet(b, p + 1);
    p[0].position[0] = 1;
    p[0].position[1] = 2;
    p[0].position[2] = -3;
    p[0].rotation[0] = .4f;
    p[0].rotation[1] = -.7f;
    p[0].rotation[2] = .2f;
    p[0].scale[0] = 2;
    p[0].scale[1] = .5f;
    p[0].scale[2] = 3;
    p[1].position[0] = -.5f;
    p[1].position[1] = 1;
    p[1].position[2] = 2;
    zeusThreeAdd(a, b);
    zeusThreeUpdate(p, 2);
    float m[16];
    zeusThreeMatrixWorld(b, m);
    report(m[12], m[13], m[14], 0);
    p[0].scale[0] = p[0].scale[1] = p[0].scale[2] = 1;
    zeusThreeUpdate(p, 1);
    float q[4];
    zeusThreeLookAt(b, 2, 4, -5, q);
    report(q[0], q[1], q[2], q[3]);
    zeusThreeGet(b, p + 1);
    float *r = p[1].rotation;
    report(r[0], r[1], r[2], q[3]);
    r[0] = r[1] = r[2] = 0;
    zeusThreeQuaternionFromEuler(r, q);
    report(q[0], q[1], q[2], q[3]);
    r[0] = .6f;
    zeusThreeQuaternionFromEuler(r, q);
    q[2] = .1f;
    zeusThreeEulerFromQuaternion(q, r);
    report(r[0], r[1], r[2], q[3]);
    for (unsigned i = 0; i < 4; ++i)
        p[1].quaternion[i] = q[i];
    zeusThreeUpdate(p + 1, 1);
    zeusThreeMatrixWorld(b, m);
    report(m[0], m[1], m[2], m[3]);
    r[1] = -.37f;
    zeusThreeQuaternionFromEuler(r, q);
    report(q[0], q[1], q[2], q[3]);
    r[0] = .1f;
    r[1] = .2f;
    r[2] = .3f;
    p[1].flags |= ZEUS_THREE_QUATERNION;
    p[1].quaternion[0] = p[1].quaternion[1] = p[1].quaternion[2] = 0;
    p[1].quaternion[3] = 1;
    zeusThreeUpdate(p + 1, 1);
    zeusThreeGet(b, p + 1);
    report(r[0], r[1], r[2], p[1].quaternion[3]);
    zeusThreeMatrixWorld(b, m);
    report(m[8], m[9], m[10], m[11]);
    zeusThreeRelease(b);
    zeusThreeRelease(a);
    char path[] = "models/robot.gltf";
    watch(zeusThreeLoadAsync(path), loaded, WEB_OK);
    path[0] = 0;
    watch(fetchArrayBuffer("robot.glb"), fetched, WEB_OK);
    watch(fetchArrayBuffer("models/robot.gltf"), fetched, WEB_INVALID);
    watch(zeusThreeLoadAsync("missing.glb"), checked, WEB_NOT_FOUND);
    watch(zeusThreeLoadAsync("tile.ktx2"), checked, WEB_INVALID);
}
int main(void) { return 0; }
