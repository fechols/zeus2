#include <three.hpp>
using namespace THREE;
static WebGPURenderer renderer;

static zeus::Task test() {
    auto swatches = co_await GLTFLoader().loadAsync("swatches.gltf");
    if (!swatches || !(co_await renderer.init())) {
        webReady(1);
        co_return;
    }
    Scene scene;
    OrthographicCamera camera(-4, 4, 2, -2, .1f, 20);
    camera.position.z = 4;
    scene.add(swatches->scene);
    auto plane = make<PlaneGeometry>(.85f, .85f);
    auto red = make<MeshBasicMaterial>(Material{.color = 0xff0000});
    auto left = make<Mesh>(plane, red);
    auto right = make<Mesh>(plane, red);
    left->position.set(-3.5f, 1.3f, 0);
    right->position.set(3.5f, 1.3f, 0);
    right->scale.x = -1;
    scene.add(left).add(right);

    auto band =
        make<Mesh>(plane, make<MeshStandardMaterial>(Material{.color = 0x808080, .metalness = 1, .roughness = .5f}));
    band->geometry = make<PlaneGeometry>(7.8f, 1.f);
    auto sun = make<DirectionalLight>(0xffffff, .85f);
    sun->position.set(3, 0, 3);
    auto parent = make<Group>();
    parent->position.set(3, 0, 0);
    parent->add(sun->target);
    scene.add(parent).add(band).add(sun).add(make<AmbientLight>(0xffffff, 1.f));

    // The closer plane's origin is farther from the camera in Euclidean distance.
    auto near = make<Mesh>(make<PlaneGeometry>(7, 1),
                           make<MeshBasicMaterial>(Material{.color = 0xff0000, .opacity = .5f, .transparent = true}));
    auto far = make<Mesh>(make<PlaneGeometry>(6, 1),
                          make<MeshBasicMaterial>(Material{.color = 0x0000ff, .opacity = .5f, .transparent = true}));
    near->position.set(3, -1.3f, .1f);
    far->position.set(0, -1.3f, 0);
    scene.add(near).add(far);
    webReady(renderer.render(scene, camera) ? 0 : 1);
}
extern "C" void webStartup() { test(); }
int main() { return 0; }
