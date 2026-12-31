#include <three.hpp>
#include <cstdio>
using namespace THREE;
static WebGPURenderer renderer;

static void report(float a, float b, float c, float d) {
    char text[128];
    snprintf(text, sizeof text, "sample %.8f %.8f %.8f %.8f", a, b, c, d);
    consoleLog(text);
}
static zeus::Task test() {
    auto parent = make<Group>(), child = make<Group>();
    parent->position.set(1, 2, -3);
    parent->rotation.set(.4f, -.7f, .2f);
    parent->scale.set(2, .5f, 3);
    child->position.set(-.5f, 1, 2);
    if (&parent->add(child) != parent.get()) {
        webReady(1);
        co_return;
    }
    Vector3 v;
    child->getWorldPosition(v);
    report(v.x, v.y, v.z, 0);
    parent->scale.setScalar(1);
    child->lookAt(2, 4, -5);
    auto q = child->quaternion;
    report(q.x, q.y, q.z, q.w);
    auto angles = [&]() { report(child->rotation.x, child->rotation.y, child->rotation.z, q.w); };
    angles();
    child->rotation.set(0, 0, 0);
    report(q.x, q.y, q.z, q.w);
    child->quaternion.setFromAxisAngle({1, 0, 0}, .6f);
    child->quaternion.z = .1f;
    angles();
    child->updateMatrixWorld();
    const auto &m = child->matrixWorld.elements;
    report(m[0], m[1], m[2], m[3]);
    child->rotation.y = -.37f;
    report(q.x, q.y, q.z, q.w);
    child->rotation.set(.1f, .2f, .3f);
    child->quaternion.set(0, 0, 0, 1);
    angles();
    child->updateMatrixWorld();
    auto &e = child->matrixWorld.elements;
    report(e[8], e[9], e[10], e[11]);
    auto copy = parent->clone();
    parent->remove(child);
    if (child->parent || copy->children.size() != 1) {
        webReady(1);
        co_return;
    }

    if (!(co_await renderer.init())) {
        webReady(1);
        co_return;
    }
    auto model = co_await GLTFLoader().loadAsync("robot.glb");
    if (!model || model->animations.size() != 2) {
        webReady(1);
        co_return;
    }
    Box3 bounds;
    Vector3 size;
    bounds.setFromObject(*model->scene).getSize(size);
    if (std::abs(size.y - 3.95f) > 1e-4f) {
        webReady(1);
        co_return;
    }
    auto mesh = static_cast<SkinnedMesh *>(model->scene->getObjectByName("Robot"));
    if (!mesh || !mesh->isSkinnedMesh || !mesh->material ||
        mesh->skeleton.getBoneByName("Claw").get() != model->scene->getObjectByName("Claw")) {
        webReady(1);
        co_return;
    }
    AnimationMixer mixer(model->scene);
    auto sample = [&]() {
        model->scene->updateMatrixWorld();
        auto bone = mesh->skeleton.getBoneByName("Claw");
        if (bone) {
            auto &e = bone->matrixWorld.elements;
            report(e[0], e[1], e[12], e[13]);
        }
    };
    auto &wave = mixer.clipAction(model->animations[0]);
    if (&wave != &mixer.clipAction(model->animations[0])) {
        webReady(1);
        co_return;
    }
    wave.play();
    mixer.update(.25);
    sample();
    wave.setPaused(true);
    mixer.update(.5);
    sample();
    wave.setPaused(false);
    if (&mixer.setTime(1) != &mixer) {
        webReady(1);
        co_return;
    }
    sample();
    mixer.clipAction(model->animations[1]).play().crossFadeFrom(wave, .5);
    mixer.update(.25);
    sample();
    mixer.stopAllAction();
    sample();
    auto claw = mesh->skeleton.getBoneByName("Claw");
    claw->rotation.z = .35f;
    claw->position.x += .25f;
    sample();

    mesh->material->roughness = .375f;
    model->scene->updateMatrixWorld();
    ZeusThreeProperties material{};
    if (!zeusThreeGet(mesh->id, &material) || material.params[2] != .375f) {
        webReady(1);
        co_return;
    }
    auto png = co_await TextureLoader{renderer}.loadAsync("stripes.png");
    if (!png) {
        webReady(1);
        co_return;
    }

    auto texture = co_await TextureLoader{renderer}.loadAsync("tile.ktx2");
    auto target = renderer.createRenderTarget(128, 128);
    if (!texture || !target) {
        webReady(1);
        co_return;
    }
    Scene scene;
    scene.environment = *texture;
    auto sun = make<DirectionalLight>(0xffffff, .5f);
    sun->position.set(2, 0, 3);
    auto rig = make<Group>();
    rig->position.x = 1;
    sun->target->position.x = 1;
    rig->add(sun->target);
    scene.add(rig).add(sun);
    OrthographicCamera camera(-2, 2, 2, -2, .1f, 10);
    camera.position.z = 4;
    auto geo = make<BufferGeometry>();
    geo->setAttribute("position", {{-1, -1, 0, 1, -1, 0, 0, 1, 0}, 3}).setIndex({0, 1, 2});
    scene.add(make<Mesh>(geo, make<MeshStandardMaterial>(Material{.map = *texture})));
    renderer.setRenderTarget(target);
    if (!renderer.render(scene, camera)) {
        webReady(1);
        co_return;
    }
    renderer.setRenderTarget(nullptr);
    scene.add(make<Mesh>(make<BoxGeometry>(), make<MeshBasicMaterial>(Material{.map = target->texture})));
    if (!renderer.render(scene, camera)) {
        webReady(1);
        co_return;
    }
    webReady(0);
}
extern "C" void webStartup() { test(); }
int main() { return 0; }
