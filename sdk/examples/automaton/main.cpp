#include <three.hpp>
using namespace THREE;

static WebGPURenderer renderer;
static Scene scene;
static PerspectiveCamera camera(39, 1, .1, 100);

static zeus::Task game() {
    if (!(co_await renderer.init())) {
        webReady(1);
        co_return;
    }
    auto gltf = co_await GLTFLoader().loadAsync("robot.glb");
    if (!gltf || gltf->animations.size() != 2) {
        webReady(1);
        co_return;
    }
    auto robot = gltf->scene;
    robot->traverse([](Object3D &node) {
        if (node.isMesh)
            node.castShadow = true;
    });
    scene.background = 0x101a37;
    scene.add(robot);
    auto mixer = make<AnimationMixer>(robot);
    mixer->clipAction(gltf->animations[0]).play();
    auto ground = make<Mesh>(make<CylinderGeometry>(3.4, 3.6, .36, 72),
                             make<MeshStandardMaterial>(Material{.color = 0x596599, .roughness = .7f}));
    ground->position.y = -1.81f;
    ground->receiveShadow = true;
    auto key = make<DirectionalLight>(0xfff0da, 3.8f);
    key->position.set(4, 6, 4);
    key->castShadow = true;
    key->shadow.mapSize.set(1024, 1024);
    scene.add(ground).add(key).add(make<HemisphereLight>(0xcfefff, 0xf7a5cc, 1.9f));
    camera.aspect = float(windowInnerWidth()) / windowInnerHeight();
    camera.position.set(3, 2, 7.7f);
    camera.lookAt(0, .25f, 0);
    renderer.shadowMap.enabled = true;
    renderer.setAnimationLoop([mixer, last = -1.0](double ms) mutable {
        mixer->update(last < 0 ? 0 : (ms - last) * .001);
        last = ms;
        if (!renderer.render(scene, camera)) {
            consoleLog("Automaton render failed");
            windowClose();
        }
    });
    consoleLog("Automaton for C++ running");
    webReady(0);
}
extern "C" void webStartup() { game(); }
int main() { return 0; }
